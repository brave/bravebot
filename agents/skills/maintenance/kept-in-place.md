# Kept in place

What an earlier split of a file said stays where it is. Those sentences are in closed issues, which
a reviewer reading a checkout does not see, so `prepare` copies the entry for a candidate's file
into that candidate's lines of the prompt in the `size`, `complexity` and `coupling` lanes. A
reviewer calls `keep` anything an entry covers unless it can say what changed since.

One `##` heading per file, the path as the scan prints it, then the issue, the items kept and the
reason that issue gave. A file with two entries has two headings. Add an entry when a split issue
says something stays; do not add one for a file that was split with nothing held back.

## crates/agent/src/turn.rs

Issue #2100. Every block that calls a label gate stays: `collect_delegates`, `answer_the_turn`,
`run_rounds`, the function that holds `render_in_place` and `declassify`, and in `one_turn` the
context-file reads and piped input, the attachment read, the streaming callback, the planner's own
turn, the whole tool-result presentation, and the tail that repeats `record_answer`. `one_turn` also
keeps building the policy. Reason: `labels.md` pins the `turn.rs` count of `Policy::present`,
`adopt_model_output`, `render_in_place`, `declassify` and `Labelled::trusted`, and a call that moves
to another file moves that file's count.

## crates/agent/src/workspace.rs

Issue #5157. `Workspace::keep_backup` stays and owns the scratch check, the checkout gap, the call
to `kept` and the test hook, between the two journal calls. `kept`, `read_regular` and `left_at`,
the shared walk helpers, the protected-restore checks in `put_back`, the confinement checks and every
trust, label and release decision stay. Only the journal operations moved to `workspace/backups.rs`.

## crates/agent/src/workspace.rs

Issue #2097. The read, write, search and git methods stay, with `make_checkout`, `checkout_for`,
`checkout_in`, `checkout_status` and `read_checkout_file`. `Workspace::grep_shaped` stays: it
compares each line of the files a search walks with the pattern, which `labels.md` lists as a place
that reads untrusted bytes to decide something. Reason: moving them moves pinned `Labelled::new`,
`Labelled::declassify`, `Policy::render_in_place` and `Policy::read_planner_argument` sites, and
needs the review in `docs/development/reviewing-for-the-rule.md`.

## crates/cli/src/main.rs

Issue #2099. The `Ok(outcome)` arm of `run_and_report` stays inline with its logic unchanged: it
checks the reply against the output schema and picks the exit status from the result (CLI-28). The
dispatch `match` in `main()` stays, because it is a table. The tests stay in `main.rs`'s
`mod tests`, because the specs cite them by path in `verified-by:`. Reason: no decision about
labelled content moves, and messages, endings and exit statuses stay as they were.

## ui/src/renderer/App.tsx

Issue #3249. `showSession`, `create`, `forkFrom`, `closeSession` and the sidebar callbacks stay in
`App.tsx`. Reason: `run-record.test.mjs` reads `showSession` from `App.tsx`, and the others share
`liveRef` and `openedLives` with the JSX.

## agents/skills/security-audit/security-audit.py

Issue #3241. The checks that enforce the labelling rule stay in `security-audit.py`: the label,
gate and key-site checks and the registers. Only the workflow and supply-chain checks moved, to
`workflow_checks.py`. The issue gives no reason beyond naming them.

Issue #5160. The check list (`mechanical_findings`), the checks, the registers, `surface`,
`changed_lanes`, `build_lane`, `tracker_entries`, `write_tracker` and the kept-answer decision
(`touches_kept_answers`, `kept_answer_findings`) stay in `security-audit.py`. Only the option parser, the
Stop hook, `--before-pr` and the writing of the surface, lane prompts, tracker and manifest moved, to
`audit_run.py`. The issue gives no reason beyond naming them.
