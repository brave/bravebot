---
id: PEERREV
title: Automated multi-round peer review
status: normative
governs:
  - crates/agent/src/peer_review.rs
  - crates/tui/src/app/side_requests.rs
  - crates/tui/src/app/actions.rs
  - crates/tui/src/app/turns.rs
  - crates/tui/src/app/keys.rs
  - crates/tui/src/state.rs
  - crates/tui/src/state/standing.rs
  - crates/tui/src/status.rs
  - crates/tui/src/command_table.rs
guards:
  - symbol: peer_review::assess
  - symbol: peer_review::read
  - symbol: peer_review::resolve_model
  - symbol: peer_review::settle
documented-by: none (gap: peer review loop documentation page is not yet written)
---

## Scope

`/peer-review` pairs an authoring session with an independent, read-only reviewer model that checks
the session's changes across bounded rounds until the reviewer passes the work, the round cap is
reached, the person stops it, or a safety gate ends the loop.

The shared state machine, argument parser, model validation, verdict parser, standing-driver
exclusivity transitions, and read-only review request live in `bravebot-agent`. Interactive command
dispatch, turn chaining, key stops, and status reporting are wired in the terminal interface
(`bravebot-tui`); desktop and RPC bridge controls are outside this spec's current scope.

One-shot `/review` turns are untouched and governed by [commands.md](commands.md). Labels, taint,
and release gates are governed by [labels.md](labels.md).

## Clauses

<a id="PEERREV-1"></a>
### PEERREV-1: only typed `/peer-review` commands start or stop a peer review loop

A peer review loop starts only from `/peer-review` typed into the input box by the person, and
stops from `/peer-review stop` or a stop key. Optional leading flags set `model=<name>` and
`rounds=<n>` (default 3, maximum 6), followed by an optional review target (`staged`,
`since <ref>`, or `commit <ref>`, defaulting to uncommitted working-tree changes) and optional
focus words. Pull request targets (`pr ...`) are refused cleanly with a note pointing to one-shot
`/review pr <n>`. Every revision name is held to safe ref syntax checks, and invalid flags or
targets are refused with a usage note and start nothing. `stop` is reserved only as the whole
argument, so `/peer-review stop checking style` treats `stop checking style` as focus text. One-shot
`/review` keeps its own command and target syntax unchanged.

**Why.** A peer review loop spends additional model requests and sends authoring turns without
further typing, so only the person's own keystroke may start or stop it. Using a dedicated
`/peer-review` command keeps one-shot `/review` (including phrases such as `/review loop handling`)
completely backwards-compatible.

`verified-by: bravebot_agent::peer_review::a_bare_command_and_standalone_stop_are_distinguished_from_focus_prose`
`verified-by: bravebot_agent::peer_review::leading_model_and_rounds_flags_precede_any_target_and_focus_in_either_order`
`verified-by: bravebot_agent::peer_review::invalid_flags_unsafe_refs_and_pull_request_targets_are_refused`
`verified-by: bravebot_tui::app::tests::commands_other::one_shot_review_treats_loop_as_ordinary_focus_prose`
`verified-by: bravebot_tui::app::tests::commands_other::the_peer_review_command_starts_reports_refuses_pr_and_stops`

<a id="PEERREV-2"></a>
### PEERREV-2: the reviewer model is resolved once in fixed order and validated before any request leaves

The reviewer model comes from explicit `model=<name>`, then the session advisor, then the
configured advisor setting, then the session's active model, then the configured default model.
Every candidate passes the service, machine-level policy, web-search refusal, and sign-in checks
before the loop arms and before any review request goes out. A model excluded by machine policy, a
model that searches the web before replying over chat completions, a model for an unconfigured
provider, a model no configured service answers for, or a model needing a sign-in is refused
cleanly, leaving the loop unarmed with a refusal note and sending no network request.

**Why.** When an explicit `model=` or advisor is configured, the reviewer is a second model; when
neither is set, the loop falls back to the session's active model in a separate read-only request
with no shared mutable context. Validating every candidate before arming prevents unintended model
substitution and keeps web-searching models out of verdicts the driver acts on.

`verified-by: bravebot_agent::peer_review::the_reviewer_model_follows_explicit_advisor_and_session_precedence_and_refuses_unusable_models`
`verified-by: bravebot_agent::turn::a_peer_review_with_a_refused_or_unconfigured_model_sends_nothing`
`verified-by: bravebot_tui::app::tests::commands_other::starting_peer_review_with_unusable_model_leaves_loop_unarmed`

<a id="PEERREV-3"></a>
### PEERREV-3: each review round is a separate, read-only, no-tools request over trusted diffs released through the model gate

Each round forks the conversation exchange without mutating it, reads the target diff through the
workspace trust map (building working-tree diffs from `HEAD` against the workspace for uncommitted
changes and for the working-tree half of `since <ref>`, using pair syntax for `since <ref>` so a
trailing dot in a ref name never turns into a symmetric range), reads trusted `REVIEW.md` rules
when present, and releases both to the reviewer model exclusively through a counted model-bound
policy gate that records the release and absorbs confidentiality so replies derived from private
workspace content carry `(T,priv)`. Oversized diffs are truncated cleanly with a truncation note.
If the target diff cannot be read (outside a git repository, an unknown revision, or a refused
path), the round fails with a refusal note and sends no request rather than letting the reviewer
pass on nothing. The request offers no tools and writes no conversation cache.

**Why.** Giving the reviewer tools would make it a second authoring turn capable of modifying files
or running commands. Releasing workspace bytes through a counted model-bound gate keeps the audit
trail accurate and preserves private labels on reviewer replies. Refusing unavailable diffs keeps
a typo in a branch name from returning a false pass.

`verified-by: bravebot_core::policy::before_peer_review_refuses_untrusted_content`
`verified-by: bravebot_core::policy::before_peer_review_absorbs_confidentiality_so_model_output_is_private`
`verified-by: bravebot_agent::peer_review::unified_diffs_render_modified_added_and_deleted_files_with_git_headers`
`verified-by: bravebot_agent::turn::a_peer_review_check_reaches_the_reviewer_model_with_no_tools_and_records_the_trail`
`verified-by: bravebot_agent::turn::a_peer_review_attaches_staged_since_and_commit_diffs_and_handles_trailing_dot_refs`
`verified-by: bravebot_agent::turn::a_peer_review_includes_trusted_review_md_and_drops_untrusted_or_credential_bearing_rules`
`verified-by: bravebot_agent::turn::a_peer_review_truncates_oversized_diffs_with_truncation_note`
`verified-by: bravebot_agent::turn::a_peer_review_emits_too_large_note_instead_of_fake_additions_for_files_over_2000_lines`
`verified-by: bravebot_agent::turn::a_peer_review_diffs_tracked_files_whose_paths_contain_spaces`
`verified-by: bravebot_agent::turn::a_peer_review_fails_cleanly_on_unavailable_diff_without_sending`

<a id="PEERREV-4"></a>
### PEERREV-4: the verdict is matched whole on the first line against PASS or CHANGES

Only the first non-empty line decides the verdict, compared for exact equality against `PASS` or
`CHANGES` ignoring ASCII case. Every line after the first carries the summary or findings. Any
other first line, including prose, punctuation, or prefixes such as `PASS, mostly` or
`CHANGES NEEDED`, is treated as unreadable and ends the review loop without guessing.

**Why.** Guessing a verdict from unconstrained prose lets ambiguous wording decide whether the
session keeps spending turns. Failing closed on unreadable replies stops the loop safely.

`verified-by: bravebot_agent::peer_review::a_verdict_is_read_only_from_an_exact_pass_or_changes_first_line`

<a id="PEERREV-5"></a>
### PEERREV-5: untrusted diffs, untrusted exchanges, and credential-bearing diffs never steer the loop

When a target diff touches any unvouched path, the driver inspects only the label, reads no byte
of the diff, sends no model request, and ends the loop with a notice stating the diff was
untrusted. When a trusted diff holds what looks like a credential, the round refuses with a
credential error and sends no model request; untrusted or credential-bearing `REVIEW.md` rules are
dropped. When the conversation exchange has already met untrusted content, the driver
short-circuits with `Verdict::Quarantined` before sending a reviewer request (and any reply that
still arrives under an untrusted context passes through output adoption and presentation and comes
back quarantined), reads none of it, branches on none of it, and ends the loop with a notice
stating the answer was not read.

**Why.** Acting on a verdict is a control-flow branch in the driver. Untrusted bytes in either the
exchange or the diff must never steer whether another authoring turn runs or what prompt it
receives, and credentials must never leave in a review request.

`verified-by: bravebot_agent::turn::a_peer_review_over_an_untrusted_exchange_comes_back_quarantined`
`verified-by: bravebot_agent::turn::a_peer_review_over_an_untrusted_staged_diff_comes_back_quarantined_without_sending`
`verified-by: bravebot_agent::turn::a_peer_review_refuses_an_unvouched_file_inside_an_otherwise_trusted_repo_without_sending`
`verified-by: bravebot_agent::turn::a_peer_review_refuses_credential_bearing_diffs_without_sending`
`verified-by: bravebot_agent::turn::a_peer_review_includes_trusted_review_md_and_drops_untrusted_or_credential_bearing_rules`
`verified-by: bravebot_tui::app::tests::commands_other::peer_review_settlement_carries_on_until_pass_cap_or_quarantine_and_vouches_for_nothing`

<a id="PEERREV-6"></a>
### PEERREV-6: trusted CHANGES findings carry on as a driver prompt that vouches for no file

When a trusted `CHANGES` verdict arrives and rounds remain, the driver sends a driver-authored
prompt naming the reviewer model, round count, target, and findings as the next authoring turn,
advances the round counter, and runs the next review round automatically once a completed
authoring turn finishes. An unanswered turn (stopped by the person or failed) skips the automatic
check and leaves the loop armed. Because the driver wrote the carry-on prompt, any `@path` inside
the reviewer's findings is plain text and vouches for no file. When `CHANGES` arrives on the final
round, or on `PASS`, unreadable, untrusted-diff, quarantined, or failed outcomes, the review loop
ends.

**Why.** Bounding rounds prevents unbounded spend when author and reviewer disagree. Treating the
carry-on prompt as driver-authored keeps a model's quoted file references from silently granting
trust to unvouched paths.

`verified-by: bravebot_agent::peer_review::a_changes_verdict_carries_on_until_the_round_cap_is_reached`
`verified-by: bravebot_agent::peer_review::a_pass_unreadable_untrusted_quarantined_or_failed_round_ends_the_loop`
`verified-by: bravebot_tui::app::tests::commands_other::peer_review_settlement_carries_on_until_pass_cap_or_quarantine_and_vouches_for_nothing`

<a id="PEERREV-7"></a>
### PEERREV-7: each review round records its model, round number, and token usage

Every completed review request adds its token usage to the session total and records a trail entry
naming the reviewer model, the round number, and the token cost, with no words of the review or
diff in the trail.

**Why.** Review rounds carry the forked conversation and diff, so leaving them out of session
accounting or the audit trail would hide what the session spent and which model answered.

`verified-by: bravebot_core::policy::a_peer_review_round_is_recorded_with_its_model_and_cost`
`verified-by: bravebot_agent::turn::a_peer_review_check_reaches_the_reviewer_model_with_no_tools_and_records_the_trail`
`verified-by: bravebot_tui::app::tests::commands_other::peer_review_settlement_carries_on_until_pass_cap_or_quarantine_and_vouches_for_nothing`

<a id="PEERREV-8"></a>
### PEERREV-8: stopping, cancelling, or clearing ends the peer review loop cleanly

Bare `/peer-review` (status) and `/peer-review stop` run immediately even while an authoring turn
is in flight, while starting forms wait for the running turn. Pressing Ctrl-C or Escape during an
in-flight review check cancels the request and ends the review loop, dropping any crossed failure
without error noise. Pressing Ctrl-C at idle stops the active peer review loop before offering to
leave the session. `/clear` ends the loop. A queued `/peer-review stop`, `/clear`, or `/exit`
pre-empts the next review round, while a queued `/peer-review <start>` does not stall an active
loop. A verdict arriving after the loop was stopped is ignored.

**Why.** A person watching a review loop go in the wrong direction needs an immediate way to check
status or stop the next review round without waiting for or aborting the current session.

`verified-by: bravebot_agent::peer_review::a_verdict_arriving_after_the_loop_was_stopped_is_ignored`
`verified-by: bravebot_agent::turn::a_stop_pressed_during_a_peer_review_reaches_the_request_and_returns_no_verdict`
`verified-by: bravebot_tui::app::tests::commands_other::the_peer_review_command_runs_status_and_stop_mid_turn_and_waits_to_start`
`verified-by: bravebot_tui::app::tests::commands_other::peer_review_check_key_stops_both_the_check_and_the_review_loop`
`verified-by: bravebot_tui::app::tests::commands_other::peer_review_settlement_carries_on_until_pass_cap_or_quarantine_and_vouches_for_nothing`

<a id="PEERREV-9"></a>
### PEERREV-9: an active peer review is visible in status and never shares the session with another standing driver

While a peer review loop is active, `/status` and bare `/peer-review` report its reviewer model,
localized target, round progress, elapsed time, and spend; when none is active, `/status` omits the
row. Starting a peer review loop clears any standing goal, repeating loops, `/after` lines, and
watches; starting a goal, loop, or `/after` stops an active peer review loop. While a peer review
is active, turns cannot arm a repeating look-again loop or a standing file watch, and `/watch` is
refused with a note naming `/peer-review stop`. A second `/peer-review <start>` while one is
running is refused. Exclusivity transitions live in `bravebot-agent`.

**Why.** Multiple autonomous drivers competing over the same session's turn boundaries would
produce conflicting prompts and unclear budgets. Surfacing the active loop in status keeps
unprompted rounds explainable.

`verified-by: bravebot_agent::peer_review::starting_a_peer_review_clears_goals_and_loops_and_blocks_turn_loops`
`verified-by: bravebot_tui::status::the_report_says_when_a_peer_review_is_running_and_omits_it_otherwise`
`verified-by: bravebot_tui::app::tests::commands_other::the_peer_review_command_starts_reports_refuses_pr_and_stops`
`verified-by: bravebot_tui::app::tests::commands_other::peer_review_and_goal_or_loop_are_mutually_exclusive`

<a id="PEERREV-10"></a>
### PEERREV-10: peer review state is ephemeral and never persisted to session records

The active peer review loop lives only in the running session's memory and is never written to the
session record on disk, so resuming a session never restarts an earlier peer review loop.

**Why.** Resuming a saved conversation to inspect it must never unexpectedly send repository diffs
and authoring turns to a reviewer model from an earlier session.

`verified-by: by-construction (peer_review is a private field of Session in crates/tui/src/state.rs and is not part of Standing or any serialized record struct)`

## Known costs

- **Unvouched repositories cannot use the automated fix loop.** Because a diff touching any
  unvouched path refuses to send a review request and ends the loop, reviewing an untrusted
  repository continues to use the one-shot `/review` path where findings go only to the person.
- **Pull request targets are not supported in `/peer-review`.** Reviewing a remote pull request by
  number or URL uses one-shot `/review pr <n>` so remote untrusted PR text cannot drive automated
  fix rounds.
