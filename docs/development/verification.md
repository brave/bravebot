# Verification

[Verus](https://github.com/verus-lang/verus) checks that a function meets its contract for every
input. A test or a fuzz target runs some inputs and finds a counterexample if it meets one; a proof
says there is none. Contracts sit on the code that ships, so an edit that breaks one fails
`make check-verus`.

## What has a contract

| Item | Contract |
|---|---|
| `Integrity::meet`, `Confidentiality::join` | Each returns the pessimistic answer |
| `sandbox_rules::quote::seatbelt_literal` | A path written into a Seatbelt profile reads back, by Seatbelt's rules for a string literal, as exactly the path, and nothing after the literal's closing quotation mark is read as part of it, so no path writes profile syntax (SANDBOX-4) |
| `sandbox_rules::quote::quoted` | An argument written onto a Windows command line reads back, by `CommandLineToArgvW`'s rules for a quoted argument, as exactly the argument, ending at its closing quotation mark, so no argument splits into two or runs into the next (SANDBOX-4). Which arguments `command_line` quotes, and what `cmd.exe` does with its line, are not proved |
| `sandbox_rules::mode::SandboxMode` | What each mode decides about a stage, as SANDBOX-22 says: only `off` leaves a stage unconfined; the machine is read only off Windows, with a home, and not under `strict`; `read-only` writes neither the session's directories, a cache, nor what a person granted for writing, keeps no network for a reason, lends no remote scope and closes the network whatever the setting; a stage is given what a request for writing would be granted only under `workspace-write` where the person allowed it and the machine is read; `strict` and `read-only` are refused on a kernel that does not govern a socket with a path. A mode reads no more of the machine than `off` and writes less than it, and `read-only` writes less than every other mode, so `looser_than_on`, `looser_than` and `is_looser_than` rank them so. Where `bravebot-agent` asks each, and what it does with the answer, is not proved |
| `sandbox_rules::seatbelt::rules` | A macOS profile refuses everything before its first grant, and every rule after that is one `sandbox_rules::spec::may_hold` allows for the parts it was built from: no rule is about the network unless egress or loopback was asked for, a listen is allowed only where loopback was and only on the loopback address, a connect only to a socket a socket row grants, the address egress is held to, or the resolver, every address and the loopback address where egress is not held, a write only where a write row or a rule `bravebot-sandbox` holds a path in place with grants it, the trust services are looked up only with the network open (SANDBOX-3, SANDBOX-31), a read is allowed only of `/` and of the read rows, process information is refused but for the process's own, and a signal reaches only what the profile started. Which paths the rows hold, their order, and the patterns of the protected names are worked out in `bravebot-sandbox` and are not proved |
| `Capability::output_label`, `Policy::observe`, `Policy::before_fetch`, `Policy::before_search` | Whatever a capability observes is labelled untrusted: a fetch and a search public, every other read private, and a write has no label |
| `CapabilitySet::contains`, `CapabilitySet::within`, `CapabilitySet::revoke_mcp_call`, `Policy::before_capability` | A capability is used exactly where the run holds it. A set narrowed by a parent holds only what both hold, so a delegate and a turn addressed to a definition hold nothing their parent lacks, and withdrawing a server's grant takes that grant and no other |
| `Label::degrades_to` | It is the axis-by-axis order taint travels in, which `crates/core/src/spec.rs` proves a lattice with `(T,priv)` and `(U,pub)` incomparable, in which the taint of two labels is their least upper bound |
| `trust::normalise`, `trust::tail_beneath` | A path is keyed as the segments that name something, in order, joined by `/`, after a `/` where the path is absolute, so a `.` segment and a doubled or trailing `/` are one rule with the path without them, and no segment is trimmed, folded or resolved (TRUST-2). A rule copied under another directory keeps what is left of its key after as many segments as the directory it is copied from has, in its own spelling (CHECKOUT-8). Which spelling of a name the map is asked under is the caller's |
| `Label::is_trusted`, `Label::is_public` | Each reads its axis |
| `Labelled::label`, `Labelled::declassify` | Each returns the label or the value held |
| `Labelled::into_trusted` | The value comes out exactly when the label is `(T,pub)`, and otherwise the labelled value comes back unchanged |
| `Labelled::relabel` | It succeeds exactly when the new label is a degradation, and keeps the value |
| `Policy::refuse_untrusted`, `Policy::read_trusted_content` | Each refuses exactly when the label is untrusted |
| `policy::shown_to_the_planner` | `Policy::present` shows the planner content exactly where it is trusted and not a picture, and every other value reaches it as a reference, for a session that did not turn quarantine off |
| `policy::shown_in_session` | In a session with quarantine off `Policy::present` shows everything but a picture, and in every other session exactly what `shown_to_the_planner` shows. A picture is never shown. A session turns it off only through `Policy::without_quarantine`, which consumes the policy, so nothing holding a built policy can change it. That the off path skips `Context::absorb` and calls `Context::hold`, and what `integrity_in_force` answers when off, are not proved |
| `Context::absorb`, `Context::hold`, `Context::fresh` | A turn's context starts trusted and public. Integrity only meets and confidentiality only joins, so nothing shown later restores what was already lost. `Policy::absorb` meets `spec_context` with what was observed |
| `Grants::spend`, `Grants::issue` | An endorsement is spent only for exactly the tool, field and value it was issued for, and a spent one is gone, so it cannot authorise a second action or another value. `Policy::consume_grant` spends from `spec_grants` |
| `board::has_budget`, `RetryCandidate::eligible`, `RetryCandidate::accepts` | A retry is accepted exactly for a positive target, matching epoch and board identity, and a matching failed or stopped attempt with finished dependencies, room for another attempt and neither rounds nor tokens exhausted (DELEGATE-53). `Board::current_retry` looks up the task by id, samples the target under lock and compares the two pairs of `Arc`s. The lookup, sampling, comparisons, dependency walk, budget accounting and changes to the board after acceptance are not proved. |
| `Stamp::still_holds` | An approval drawn at one stamp still holds at another exactly when the path's revision is equal, and, where a person was asked, the count of started programs is equal too. Where nobody was asked, the count is not compared |
| `Stamp::vouch_still_holds` | A vouch needs the same stamp comparison as a write approval and, when a person answered, a matching file change token. The agent samples and compares the metadata; the proof checks how the guard uses that comparison |
| `completed_integrity` | A name a completed write left holding the replaced file's bytes is trusted only where those bytes were trusted and its directory's rule trusts it. A name changed after the write entered, or holding untrusted bytes, is untrusted. Every other name is recorded as `FileEffect::complete` records it (TRUST-4) |
| `trusted_by_the_write` | A completed write records a name's trust as write-made, which a paired device's scope leaves out, only where the name is trusted and no decision of a person already trusted it by a rule of its own (HOST-15). What `trusted_by_a_decision` answers, and what `trust_written` and `trust` record, are not proved |
| `Labelled::new`, `Labelled::trusted`, `Label::new` | Each builds the value and label it is given, `trusted` at `(T,pub)` |
| `Policy::read_planner_argument`, `Policy::promote_confined_read` | Each passes exactly when the argument is public and the planner's context has met nothing untrusted, and `promote_confined_read` returns `(T,pub)` |
| `policy::private_delegate_choice` | The delegate gate refuses a `spawn_agent` call exactly when its model, its effort, or any model it names for one of its delegates has a label that is not public, as `spec::a_delegate_choice_is_private` states, and names the effort only where the model is public and the effort is not (AGENT-9). The gate calls it a second time with the call's temperatures in the place of its efforts, so the same property refuses a private temperature (AGENT-10). The refusal text and the comparison with the allowed names after the declassify are not proved |
| `Policy::declassify`, `Policy::declassify_into_place` | Each releases exactly the slots the release plan named before any content was seen, `declassify_into_place` only to the destination named with the slot |
| `Policy::declassify_into_workspace`, `Policy::declassify_written_into_workspace`, `Policy::declassify_checkout_into_workspace` | Each returns the value at public with the integrity it had, so a release never raises integrity |
| `Policy::endorsed_for_reading` | `read_output`, `promote_vetted` and `promote_vetted_picture` hand a slot to the planner only where it is the kind the gate serves and a single-use endorsement for it was issued |
| `Policy::promote_a_tool_list`, `Policy::promote_a_server_move` | Each passes exactly when a single-use endorsement for the server's alias was issued, and returns `(T,pub)` |
| `Policy::release_reference_image` | The bytes of a reference image for `image_generate` are released exactly when a single-use endorsement for that tool, field and path was issued (IMAGEGEN-12). The trail line is `external_body` |
| `ReleasePlan::contains`, `ReleasePlan::allows_into`, `Policy::precommitted`, `Policy::precommitted_into` | A slot is precommitted exactly where the plan the turn began with names it, and released to a place exactly where the plan names that slot with that destination byte for byte |
| `Policy::record_note`, `Policy::promote_reference_for_read` | A note a person typed is kept at `(T,pub)`, and a reference promoted for a read comes back `(T,pub)` |
| `Policy::adopt_edited_body` | It adopts a body a person edited exactly when the proposed body was `(T,pub)`, and records the saved body at `(T,pub)` |
| `Policy::record_answers` | It records a reply exactly when the questions were trusted, at the questions' own label |
| `Policy::label_user_command_output`, `Policy::label_user_configuration`, `Policy::label_kept_fact` | Each gives the first label its provenance names: `(T,priv)` for a command the person typed, `(T,pub)` for their configuration, and trusted at the confidentiality the fact was kept at |
| `Plan::can_be_remembered` | It allows a line exactly when everything that decides what each step does is in the entry `a` records, as `spec::plan_is_its_entries` states over every field of `Plan` and `Step`: no file written or read by name, no reference fed in, no assignment, and no route that opens a file. A route that opens none (a stream sent to `/dev/null`, or `2>&1`) is allowed because the entry holds it: `spec::command_is` compares routes, so the entry made for `sh check.sh > /dev/null` does not cover `sh check.sh` |
| `Plan::can_be_remembered_as` | It allows a request exactly when its plan can be remembered and it asked for no scope, did not ask to run with no profile, and writes no protected path. `Plan::vouch` makes the only `Vouch`, and `Policy::remember_vouch` records only from one |
| `policy::run_reason` | A line carrying a value the person registered as private, private input, a requested scope, a write, an assignment, and a line outside the root that no entry names are always put to a person, and so is a line an `ask` or `deny` rule matches. A line goes unasked only on the answer that covers it, and a fed reference only on an `allow` rule or the audited table |
| `policy::output_label` | Output is trusted only on a proof from the audited table or a vouch for every step, never for a line that asked for a scope or to run unconfined, and never on a vouch for a line carrying an assignment or fed untrusted content. The opaque label it is handed is read as untrusted whatever its integrity |
| `Policy::environment_admits`, `compare::inherits_none`, `compare::inherits`, `compare::same_variable` | An audited step is proven from its environment only where the table has an entry for its program, the caller said which variables the step inherits, and none of them is a variable the entry names, compared without regard to ASCII case on Windows and as written elsewhere (CMDLINE-8). Which names `bravebot-agent` passes and which variables an entry names are not proved: `inherited_names` and `environment_of` are assumed to return them |
| `policy::audited_name` | The name the audited table is asked about for a resolved program is the name after its last separator off Windows and the whole path on Windows, and there is none where that is not text, so both the table and `environment_admits` are asked about that name (CMDLINE-8). What `Path::file_name` and `Path::to_str` return is not proved: `path_as_text` and `file_name_as_text` are assumed to answer them |
| `pure::roles_of`, `pure::walk`, `pure::may_be_an_offset` | Given what `recognise` makes of each word of an audited call, the word after an option that takes the next word is its value, every word after `--` is an operand, and any other word has the role `recognise` gives it, and the call is refused where such a word has none. Given those roles, a call is read only where no option follows an operand, every option that takes the next word has a value after it, and every value follows the option that takes it, and its operands are exactly the words read as operands, in order. An `od` call may be an offset where any operand begins with `+` or any after the first with an ASCII digit (CMDLINE-8). What `recognise` makes of a word, and what `reads` does with the operands after the walk, are not proved |
| `policy::write_reason`, `WriteReason::asks` | A write to a destination nobody has read or to a protected path is always put to a person, whatever a rule says, and so is one an `ask` or `deny` rule matches. A write goes unasked only on an `allow` rule, or on the trust map where it answers: never into a path nobody has vouched for, and never with untrusted data into a trusted path |
| `policy::fetch_reason`, `FetchReason::asks` | A fetch of a URL carrying a value the person registered as private is always put to a person, whatever a rule or a kept host says. Otherwise a fetch goes unasked exactly where an `allow` rule names its host |
| `policy::mcp_reason`, `McpReason::asks` | A call to a server's tool is always put to a person where the server's declaration asks about every call or the arguments are private, whatever a rule or a standing answer says, and so is one an `ask` or `deny` rule matches. It goes unasked only on an `allow` rule or, where no rule matched, on an approved plan or the person having said to stop asking |
| `policy::search_reason`, `SearchReason::asks` | A search goes unasked only where an `allow` rule for the family answers and the planner's context is public. A context that holds private content is always put to a person, whatever a rule says, and so is a search an `ask` or `deny` rule matches |
| `punycode::adapt`, `punycode::digits_of` | The Punycode arithmetic of a host name outside ASCII never wraps, for every label: the bias `adapt` returns is below 288, and each digit `digits_of` writes is below 36. `encode` and `to_ascii`, which call them over a label's code points, are not proved |
| `trust::meet_of_rules`, `policy::weakest_name` | A subtree or a file asked about under several names is trusted only where every rule bearing on it, and every name, answers trusted. An undecided boundary, a name nothing answers, and a file with no name count as untrusted, so a rule can only lower the answer (`spec::a_meet_of_rules_is_trusted_only_where_every_rule_is`) |
| `trust::weakest_decision`, `trust::weaker`, `trust::strength` | Where several spellings of one name hold a decision, the one that grants least decides: a distrust before an undecided boundary before a trust |
| `Standing::authorizes`, `Grant::allows` | A request from a device is allowed exactly where the host holds the device as paired with a grant that covers the operation, as `spec::device_verdict` states: a device with no record and a revoked device are never allowed whatever grant they held, a `read` grant covers reading and never control, and a `control` grant covers both. The answer is read from what the person did on the host alone, with no input from the request (`spec::a_request_is_allowed_only_for_a_paired_device_whose_grant_covers_it`) |
| `Scope::covers` | A session's scope is inside the ceiling a device was approved for exactly where none of its twenty-one fields is past it, as `spec::field_widened` states for each: a granting list holds nothing the ceiling's did not, a restricting list holds all of it, an undecided path of the ceiling's may be replaced by a distrust and no other path is undecided, an `ask` rule may be replaced by a `deny`, the sandbox reads and writes no more, the permission mode is no further along its order, `reads_stay_in_workspace` is not turned off, and the other booleans are not turned on, automatic vetting in neither direction. `spec::a_scope_covers_itself` proves a scope is inside the ceiling it is. The list of which fields went past is built by `flagged` and checked by the tests, and the contract states only that it is empty exactly where nothing did |
| `permissions::starts_under` | Where the volume's case is one answer, a rule about a full path is copied beneath a checkout exactly where each segment of the place it is copied from is the rule's segment in its bytes, or, for a `deny` or `ask` rule, in the form every canonically equivalent spelling shares (PERM-7). A grant is copied only where the bytes are equal, and `spec::a_restricting_rule_starts_under_wherever_a_grant_does` proves a `deny` or `ask` rule is copied wherever the same grant would be. What the canonical form is, which `same_form` asks `trust::canonical_form`, and the path where each directory's case is asked, are not proved |
| `trust::covers_bytes` | A trust-map key covers another segment by segment: the root covers every key, the empty key every key that is not a full path, and any other key itself and what is beneath it after a `/`, so `src` never covers `srcfoo`. `covers_spelled` asks it of the two keys' bytes. Folding case and Unicode canonical equivalence (`fold_case`, `fold_simple`, `canonical_form`) happen before it and are not proved |
| `Step::from_a_pattern`, `Step::patterns_are_read`, `command::proven_positions` | A step proves its read only where every argument a filename pattern produced is one the program reads as a path: `proven_positions`, which `Policy::read_proven` takes a step's read positions from, hands them on exactly where `patterns_are_read` holds, and otherwise the step proves nothing, so a name a pattern matched is never trusted output of a program that prints it (CMDLINE-4). An empty list of marks marks no argument, a list one for one with the arguments marks the ones it says, and a list of any other length marks every argument. Which positions `pure::reads` names for a program is not proved |
| `TrustedPrograms::covers_every_step` | Every step a plan runs, including each step inside a `$(...)`, has an entry equal to it in file, start path, arguments, routes and tree |
| `Remembered::covers`, `RememberedStep::matches`, `Shape::matches` | A remembered line covers a plan exactly where the lines are joined the same way and each step matches in name, file, start path, assignments, routes and arguments, with a number slot admitting only a number, and the step carries no expansion |
| `permissions::ruling_of` | A matching `deny` decides over every other rule, an `ask` over an `allow`, and an `allow` only where nothing restricts |
| `permissions::env_program` | Where the program `env` runs starts is exactly where `spec::env_reading` says PERM-20 puts it: its options until `--`, `-u` and `--unset` with the next word, every word holding an `=` as an assignment, a word starting with `-` that holds an `=` as one after an assignment, then the program. An option the table does not list, or nothing left to run, leaves the line matched as `env` itself. `spec::the_program_env_runs_assigns_nothing` proves the program holds no `=`, so `env A-B=1 git push` is matched as `git push`, and that where no `--` before it ended the options it does not start with `-`, so `env -X git push` is matched as `env`. The word tests `env_ends_options`, `env_flag`, `env_takes_a_value`, `env_option` and `env_assigns` are one comparison each and are assumed |
| `permissions::pipeline_decision` | A `deny` on any stage denies a pipeline, an `ask` on any stage asks, and a pipeline is allowed only where it has stages and every one is allowed |
| `permissions::names_it_or_above` | A path pattern covers a path where it names the whole path, and a `deny` or `ask` pattern also where it names any prefix of it, the empty prefix included, so a rule naming the workspace or the filesystem root covers every path under it (PERM-3). A grant covers only what it names. `PathPattern::matches` hands it the pattern, the path and how case is compared, and it chooses each prefix it asks about as a length into that path. `names_prefix`, which slices the path to that length and asks `PathPattern::names`, is assumed, so whether a pattern names a prefix, from its wildcards and case, is not proved |
| `Policy::before_fetch_rules`, `Policy::before_search_rules`, `Policy::before_mcp_call_rules`, `Policy::before_read`, `Policy::refuse_denied_write` | Each refuses exactly where a `deny` rule covers the action: the host, the search, the call, the path read, and for a write the path edited or read. `Policy::rules_for_*` are assumed to return what `Permissions` says, which matches patterns Verus does not read |
| `credentials::hex_value`, `credentials::sextet_of` | Each gives the value of a hexadecimal or base64 character exactly where the byte is one, and nothing for any other byte |
| `network_text::is_network_bytes` | A name is read as on another machine or a device, from its encoded bytes alone, exactly as `network_text::is_network_path` says: it starts with two separators, each `\` or `/` in any mix, except the verbatim form of a drive (`\\?\C:\work`), or it starts with `\??\` and what follows is not a drive. A drive path, a name from the root of the current drive and a relative name are not. The answer is the same on every host, so a name a checkout, a settings file or a link supplies is refused before a Windows call on it connects to its host (TRUST-18, RECALL-1, LINK-3). `bravebot-filetype` includes the module by path and `bravebot_filetype::network_path::is_network_path` calls it, so every caller reads the bytes the proof covers. `bravebot-core` has no copy |
| `credentials::escape_at`, `credentials::percent_bytes` | Every offset read is inside the text, a whole `%` escape is always decoded, including one that ends the text, and the output is never longer than the input and is shorter where an escape was decoded |
| `credentials::base64_bytes` | Fewer than eight bits are held between characters and the bits held are below two to the power of how many are held, so no shift is by 32 or more, no mask underflows, and there is at most one byte out for each character in |
| `carried_ipv4::carried_octets`, `carried_ipv4::starts_with`, `ambient::dotted_octets` | An IPv6 address is read as the IPv4 address in its last four bytes exactly where its first twelve are `::ffff:0:0/96` or `64:ff9b::/96`, so `::1` is never read as `0.0.0.1` (`carried_ipv4::loopback_carries_no_ipv4`). `carried_ipv4` is a module of `bravebot-sandbox-rules`, which `bravebot-sandbox` calls for the host list and the public check, and `bravebot-core` includes it by path, so both read the bytes the rules do. A numeric host spelled in dotted parts is an address only with at most three earlier parts, each below 256, and a last part below 256 to the power of the bytes left, which fill the address from its end, most significant first. No part's low bytes stand in for a part too large, so `169.254.169.256` and `169.254.65705` are not the metadata service's neighbours (CRED-5). How `part_value` reads a part's digits in decimal, octal or hexadecimal is not proved |
| `url::split_at_port`, `url::port_from` | An authority splits exactly as `spec::authority_split` says, for the socket comparison (SERVERS-11): the host ends at the first `:`, or where it opens with `[` after the first `]`, so a colon inside the brackets separates no port and what is inside them is not checked, and every offset read is inside the authority. Nothing after the host is a host with no written port, a `:` and one or more ASCII digits spelling a number no greater than 65535 is a host with that port, read without wrapping however many digits are written, and anything else names no socket, so a valid split is never refused either. `split_port` slices the authority with `split_at_checked` at the offset `split_at_port` returns, which is the end of the text or a `:`, so a character boundary, and names no socket where it is not one; `socket_of`, which reads the scheme and builds the key with `format!`, is not proved |
| `paging::within` | Adding the bytes a line takes to the bytes a page holds never wraps, and it returns the new count exactly when that is at most the bound. Which lines `read_git` counts, and what it does with the answer, are not proved |
| `paging::keeps` | An answer collected in chunks keeps the next one exactly where none was left out before it and the bytes held with it are at most the cap, so what a worker writes never passes the cap and has no gap (WORKER-6). That `bravebot-peer` asks it of every chunk, and marks the answer cut where it says no, is checked by tests and not proved |
| `counts::saturating_token_sum` | The sum of two token counts a gateway states is their sum where it fits in a `u64` and `u64::MAX` where it does not, as `spec::held_at_the_largest` states it over unbounded integers, and is never below either count, so it never wraps (`spec::a_held_sum_is_never_below_a_count`). Which figures `bravebot-aichat` and its callers add with it is not proved |
| `policy::a_goal_meets_a_validation` | The delegate gate refuses a call's goal exactly where the call names one and the definition validates its work with a command (DELEGATE-74). What the gate reads the two answers from, and the refusal text, are not proved |
| `policy::share_of_total` | The share of a `spawn_agent` call's `total_budget` that each delegate carries is the total divided by the number of delegates, a call of none counting as one, and is the largest figure for which the delegates together carry no more than the total: `share * delegates <= total < (share + 1) * delegates` (DELEGATE-69). Whether the gate reads the figure only after the integrity gate, that a share of zero is refused, and that `capped_by_call` and `lower_budget` only lower a bound (a `min` of two counts), are checked by tests and not proved |
| `excerpt::window` | The characters quoted around a position a parser reported in the planner's call text are inside the text and at most `HEAD`: at most `BEFORE` before the position and `AFTER` from it, cut short only at an end of the text, with a position past the end read as the end and no position giving the first `HEAD`. The window is counted in characters, so its ends are character boundaries. |
| `excerpt::byte_at`, `excerpt::ends_by` | The byte a parser's line start and column name is inside the text or is no answer, with the end of the text an answer, and is their sum, which never wraps; a character ends by a byte exactly where its start and width add up to no more than it. `excerpt::around` and `char_index`, which walk the text's lines and characters with iterators and hand these the counts, are not proved (TOOL-7) |
| `ask::is_the_question_that_sends` | The question a form draws as this program's own question of whether to send is the last one of a form that confirms, and no other: never one of a form that does not confirm, such as a worker's permission request. That the interfaces draw every other question behind the margin is checked by tests and not proved (SERVERS-28, WORKER-11) |

`verify/mutations.txt` lists a defect for each, and `make check-verus` requires Verus to refuse
every one.

`contrib/check-verus-sweep.py` makes the defects nobody listed. It changes one token at a time in
the body of each function Verus proves against a contract: `==` and `!=`, `&&` and `||`, `true`
and `false`, a dropped `!`, `<` and `<=`, `>` and `>=`, `Integrity::Trusted` and `Untrusted`,
`Confidentiality::Public` and `Private`, and `Ruling::Allow` and `Ask`. A change Verus verifies
survives, and `make check-verus` fails unless `verify/survivors.txt` lists it with the reason it is
acceptable. It fails as well where a listed change no longer survives.

Most contracts here state one direction: what a gate always asks about or refuses, and when output
may be trusted. They do not state that a gate lets through what it may. A change that makes a gate
stricter meets such a contract and survives, and its entry in `verify/survivors.txt` says so. A
unit test is what pins that a gate is not stricter than it has to be. A survivor that lets more
through is a contract that does not say what it is for, so strengthen the contract instead of
listing it.

`verify/history.rs` is a copy of three fixes from the history, 3facf14a, e0cd1903 and 20ce6086,
with a contract each, written before the crates they are in carried contracts. Verus refuses each
under the `before_<commit>` cfg that restores the code before the fix. A copy can drift from the
code, so a fix there moves into its crate as a contract when the crate is set up for Verus.

## When to write one

Code a reviewer would otherwise have to trust gets a contract. Write one with:

- a gate, or anything that decides from a label, so the outcome is stated as a function of the
  label and not of the content;
- a change to the label lattice or to `Labelled`;
- arithmetic, an index or a slice on a length or an offset that came from outside: a frame header,
  a reply, a file, a prompt the person edited. A wrapped sum or a slice past the end is a crash
  under `panic = "abort"` or a wrong number in a release build. 3facf14a, e0cd1903 and 20ce6086
  were each this, and each shipped.

A fix for a panic or an overflow comes with the contract that refuses the old code, and a mutation
that restores it. That is the regression test that holds for every input.

## Writing one

`bravebot-core` and `bravebot-sandbox-rules` are set up for Verus. Verus reads a crate from its
root with no dependencies, so a decision in a crate that has some, such as how `bravebot-sandbox`
quotes a path into a profile, is moved to a crate that has none before it gets a contract. Each
crate's `lib.rs` imports the Verus prelude behind `cfg(verus_keep_ghost)`, which Verus sets and
nothing else does, so a build without Verus compiles none of what follows.

A function's contract is an attribute on it:

```rust
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::meet(self, other),
))]
pub fn meet(self, other: Self) -> Self {
```

- `requires` states what the caller owes, `ensures` what the function returns, and a loop takes
  `invariant` and `decreases` the same way, on the loop. Verus checks a `requires` only at a
  caller it verifies, so a function with a caller Verus does not verify checks its input and
  states the result in `ensures` instead. The ledger lists each `requires` as an assumption, so a
  new one shows in the diff with its callers for a reviewer to check.
- A module that holds a contract imports `vstd::prelude::*` behind `cfg(verus_keep_ghost)`, and
  a crate with a contract on a loop enables `proc_macro_hygiene` behind the same cfg, as
  `crates/core/src/lib.rs` does.
- A type a contract reads takes `#[cfg_attr(verus_keep_ghost, verus_verify)]`, and
  `derive(Structural)` there too where a contract compares it with `==`.
- Definitions a contract names, and proofs, go in `crates/core/src/spec.rs` inside `verus! { }`.
  Write them from what the code is for, not by copying the body: a spec copied from the code proves
  the code equals itself. A proof of what a spec clause says is cited under the clause as
  `verified-by: bravebot_core::spec::<proof>`, and `make check-spec` fails if it does not exist.
- A private field is read in a contract through a `closed spec fn` written beside the type, as
  `spec_label_of` and `spec_value_of` are in `crates/core/src/value.rs`. A spec function exists only
  for Verus, so it opens nothing in a build, and it is not a function of the type's own.
- A function Verus cannot read, such as one building a `String` with `format!`, takes
  `verus_verify(external_body)`, and then its contract is assumed rather than proved. Keep such
  functions to the ones a reviewer can check by eye, and say in the pull request which they are.
  `verify/contracts.txt` lists each one, with every other place Verus is told to accept something
  without proof, so a new one shows in the diff.

Then:

1. Add a mutation to `verify/mutations.txt` that breaks what the contract states, and run
   `make check-verus`. The crate has to verify and the mutation has to be refused.
2. Run `python3 contrib/check-verus-contracts.py --write`, which records the contract, and any
   assumption the change adds, in `verify/contracts.txt`.
3. Say in the pull request what each new contract states and which mutation shows it can fail.

## What the checks hold

- `make check` and `make check-scripts` run `contrib/check-verus-contracts.py`, which needs no
  toolchain. It fails when a contract in `crates/` differs from `verify/contracts.txt`, so a
  contract that is removed, added or weakened shows in the diff. It fails the same way when an
  assumption is added or removed in a file that holds Verus code: an `external_body`, `external`,
  `external_*_specification`, `assume_termination` or `assume_compatibility_with_trait_spec`
  attribute, an `assume` or `admit`, an `assume_specification`, or a contract with a `requires`. Verus verifies a crate with
  any of these, so the ledger is what shows a reviewer each one. CI runs it in the Security job.
- `make check-verus` runs Verus. Each crate in `CRATES` in `contrib/check-verus.py` has to verify,
  each mutation has to be refused, each change `contrib/check-verus-sweep.py` makes has to be
  refused or listed in `verify/survivors.txt`, and `verify/history.rs` has to verify and be refused
  under each `before_<commit>` cfg.

`make check-verus` takes over an hour, so it does not run on a pull request, on the merge queue's
branch or on a push to `main`. It runs in two places:

- CI's `Verus` job in `ci.yml` runs it on a version tag (`v*`) and on a manual run of the CI
  workflow. A release tag is checked there, but the release pipeline does not wait for the job, so
  the person tagging confirms it ([releasing.md](releasing.md)). On a pull request, the merge queue and a push to `main` the
  job is skipped, which reports as passing, so the required `Verus` context does not hold a merge.
- The [Verus nightly](../../.github/workflows/verus-nightly.yml) workflow runs it against `main`
  every day, and on a manual dispatch. When the run fails it opens an issue titled
  `Verus check fails on main`, labelled `infrastructure` and assigned to netzenbot. While that issue
  is open, a later failing run adds a comment to it and opens no second issue. Close the issue once
  a run passes.

A change to a contract, a mutation or a survivor is therefore first checked by Verus on the next
nightly run, up to a day after it merges. To check one before merging, run `make check-verus` here,
or dispatch the `CI` or `Verus nightly` workflow on the branch. A failing dispatch on a branch opens
no issue: read the result on that run's page. The issue is filed only for a run of `main`. A tag
cut from a commit that fails the check fails its `Verus` job, whether or not the issue is open or the
failure is already fixed on `main`. The `Proof weakened` workflow below
runs on every pull request and needs no Verus run.

Both jobs install the release `VERUS_VERSION` names with `make verus-install`, which refuses a
download that does not match `VERUS_SHA256`, and the toolchain `VERUS_TOOLCHAIN` names. A bump of
the release changes all three together.

A pull request that weakens what these hold is flagged for a person. After CI runs on a pull
request, the `Proof weakened` workflow runs `contrib/check-verus-weakened.py` against the merge base
and lists in its job summary every contract the change removes or changes, assumption it adds,
mutation it removes and survivor it adds, counting a line the ledger already holds once more, and
every edit to `spec.rs`, `verify/history.rs` or a script that runs the checks. The list is a
`Proof weakened` entry in the pull request's checks, neutral where it lists anything and success
where it does not, so it blocks nothing. A change that holds code the base proved to less labels the
pull request `proof-weakened`: a contract removed or changed, a mutation removed, and an assumption
or a survivor added on a function or loop the base had a contract for. An assumption or a survivor
on one the base had no contract for is new code resting on something taken without proof, such as
an `external_body` wrapper for `str::chars`. It weakens nothing the base proved, and is listed apart
and labelled `proof-assumes`, since a wrong `ensures` on such a wrapper still makes every proof that
calls it prove nothing. The ledger names an item by its file and name, so a new function that shares
a name with a contracted one in the same file is counted as the contracted one, which errs toward
`proof-weakened`. An edit to one of those files weakens nothing by itself, and is listed apart and
labelled `proof-tooling-changed`. Each asks bbondy and darkdh to review, except the author and a reviewer
whose latest review of the pull request approves it, so a push after an approval, a merge of the
base included, does not ask that reviewer again. A label whose list is empty comes off. It runs from
the default branch with that branch's copy of the script, on the commit GitHub says CI ran on, so a
pull request can change neither the script nor which pull request is labelled, and its code is
read with `git show` and never run.
It blocks nothing, since a changed contract can be a stronger one and an assumption added can be
the price of a proof, so the pull request says why each item is right. `make check-verus-weakened`
prints the same list here. A function that should have a contract and was given none changes no
line of the ledger, and this does not see it.

`crates/core/src/spec.rs` and the scripts have code owners in `.github/CODEOWNERS`, so GitHub asks
an owner to review a change to them, and a definition a contract names lives in `spec.rs`.
`verify/` has no code owner. A contract that is removed or weakened in the crate has to change
`verify/contracts.txt` to pass, and the `Proof weakened` workflow asks bbondy and darkdh to review
that change, a mutation removed, a survivor added to `verify/survivors.txt` and an edit to
`verify/history.rs`. A change to `verify/` that only strengthens the checks asks nobody. The `main`
ruleset does not require a reviewer's approval, so the `proof-weakened` and `proof-assumes` labels
are what tell a reviewer to read it. The body a contract holds needs no owner, because Verus checks it.

## Running

Verus ships as a release archive that runs on the Rust toolchain `VERUS_TOOLCHAIN` names, through
rustup. On x86_64 Linux, `make verus-install` downloads and checks the release and prints the
directory to put on `PATH`. Elsewhere, install the release `VERUS_VERSION` names from
<https://github.com/verus-lang/verus/releases>. Then put `verus` on `PATH` or set `VERUS`, and run:

```sh
make check-verus
```

## What is not proved

- That the driver reaches untrusted bytes only through a gate. That is the type system and the
  counts in [specs/labels.md](../specs/labels.md).
- What a gate emits or records. `Policy::allow` and `Policy::deny` build their messages with
  `format!` and are `external_body`, so `read_trusted_content` is proved to refuse exactly when it
  should, and not proved to emit the event it does.
- What `read_trusted_content` returns. It returns a clone of the value, and Verus has no
  specification for the `Clone` that `Labelled` derives. A `Clone` written out with a contract is
  code with access to the private fields, which `check_labelled_impls` in the security-audit skill
  refuses.
- That a closure handed to `render_in_place` or `render_pair_in_place` decides nothing.
- What `read_output`, `promote_vetted` and `promote_vetted_picture` return. `SlotStore` is opaque
  to Verus, so their contract is the one on `endorsed_for_reading`, the question each asks before it
  reads the slot.
- That a release plan, an endorsement or the context integrity is what the session holds.
  `Policy` is opaque to Verus, so `release_plan`, `consume_grant` and `context_integrity` are
  assumed to answer the uninterpreted `spec_release_plan`, `spec_granted` and `spec_context`.
  Which slots and destinations a `ReleasePlan` names is proved of the plan itself, so
  `precommitted` and `precommitted_into` are proved from `release_plan`. `Policy::absorb` is assumed
  to meet `spec_context` by handing the observation to its `Context`, whose `absorb` is proved, and
  `consume_grant` to spend from `spec_grants` by handing the call to its `Grants`, whose `spend` is
  proved.
- That the note `Policy::record_note` keeps is the one `Policy::take_note` hands on. `keep_note` is
  assumed to set the uninterpreted `spec_note`, and `record_note` is proved to keep a `(T,pub)`
  note there.
- Which path `Policy::promote_reference_for_read` promotes. `SlotStore` is opaque to Verus, so
  `path_of_reference` is assumed, and the contract says only that the path comes back `(T,pub)`.
- Any gate without a row above.
