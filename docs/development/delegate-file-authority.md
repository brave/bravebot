# Testing shared file authority

A parent and its delegates share current file decisions while their capabilities, routing,
quarantines and conversations remain separate. The governing contracts are
[TRUST-4](../specs/trust-map.md#TRUST-4) for file effects,
[DELEGATE-11](../specs/delegation.md#DELEGATE-11) for decisions shared with delegates,
[RUN-4](../specs/tools/run.md#RUN-4) for command output, and
[SESSION-2](../specs/sessions.md#SESSION-2) for saved backup bytes. Their `verified-by` entries
name the tests that pin each requirement.

This guide covers tests of overlapping effects and their readers. For checkpoint eligibility,
restoration and session handoffs, see [Testing undo coverage](undo-coverage.md).

## Regression cases

The [turn tests](../../crates/agent/tests/turn.rs) exercise real delegate tools, subprocesses and
captured planner requests. Collection order must not decide file trust: test both collection
orders and both write orders, with an untouched sibling to detect changes to unrelated paths.
Hold writers at observed events so parent and sibling reads happen before collection.

| Case | What the test must distinguish |
|---|---|
| Trusted write followed by an untrusted overwrite | Disk bytes, the current map and the next planner request must reflect the later effect. Collecting the earlier writer must not restore its grant. |
| Read while a write is in progress | Readers must see distrust from effect entry until completion. An error after replacement must leave distrust; a successful write must not overwrite a newer decision. |
| Two writers to the same path | The second is refused as contention before writing. An independent path remains writable. Staleness and contention must stay distinct because callers handle them differently. |
| Foreground redirection | Pause a real process after it writes and read the destination before releasing it. Check success, command failure, parent failure and observed cancellation, including process cleanup. An untaken branch must leave its destination unchanged. |
| Output based on file trust | An intervening file effect must invalidate the command's earlier proof, including a same-label effect. Check explicit and automatic background output delivery, with an unchanged-state control. |
| Approval after a preview | A write between preview and answer must prevent the approval from granting trust to the newer version. The same approval with no intervening write must still work. |
| Backup serialization | A stale pre-turn grant or a later grant must not authorize bytes captured as untrusted. Check trusted controls and exclusion of both raw and base64 sentinels from the saved record. |
| Credential attribution | Identical prior bytes with different capture trust must produce distinct decisions. Untrusted prior bytes cannot excuse a credential as already present. |

## Where to test

- [Workspace unit tests](../../crates/agent/src/workspace.rs) pause writes after replacement to
  exercise live readers, conflicting writes and injected failures.
  [Workspace integration tests](../../crates/agent/tests/workspace.rs) cover relative and absolute
  names, added directories, scratch paths and independent writes.
- [Policy tests](../../crates/core/src/policy.rs) check approvals against the version shown to the
  person. Keep both stale-preview and unchanged-preview controls.
- [Tool tests](../../crates/agent/src/tools.rs) exercise background output proof revalidation.
  The turn tests cover the wiring from approved commands to file effects and planner requests.
- [Manifest tests](../../crates/agent/tests/manifest.rs) cover credential attribution for file
  replacements. These are a separate caller of the write boundary and need their own tests.
- [Terminal session tests](../../crates/tui/tests/sessions.rs) exercise backup capture provenance
  through actual session save/load, including executor redirection.

## Running and assessing the tests

Focused entry points include:

```sh
cargo test -p bravebot-agent --test turn overlapping_delegate_writes
cargo test -p bravebot-agent --test turn foreground_redirection_quarantines
cargo test -p bravebot-agent --lib workspace::tests
cargo test -p bravebot-tui --test sessions backup_capture_trust
```

Use `BRAVEBOT_ALLOW_UNCONFIGURED_BUILD=1` when backend credentials are unavailable. Follow
[checks.md](checks.md) for checks required by the changed files and consumers, and
[testing-preflight](../../agents/skills/testing-preflight/SKILL.md) when choosing assertions.

Useful fault experiments include omitting distrust at effect entry, replacing capture integrity
with a stale snapshot's grant, and accepting a preview approval after the path changed. Record
observed failures, checks and gaps for the exact revision in the PR's testing summary. Separate
results demonstrated by a failing experiment from coverage inferred by reading the code.

## Measured delegate throughput

This compares one turn of 30 delegates on the build before the boundary change
([#3765](https://github.com/brave/bravebot/pull/3765)), `7f721d5e18`, and on the build with it,
`4169c88f65`. That pull request also fixed five unrelated defects. The figures describe those two
commits, not later ones.

### Method

- **Builds.** `BRAVEBOT_ALLOW_UNCONFIGURED_BUILD=1 cargo build --release --locked -p bravebot-cli`
  with rustc 1.99.0, one checkout and target directory per commit.
- **Machine.** macOS 26.6, 18 logical CPUs, 128 GiB. Other builds ran on it at the same time, so
  each row gives the one-minute load average when its run started.
- **Model.** Claude Haiku 4.5 (`anthropic.claude-haiku-4-5-20251001-v1:0`) on Amazon Bedrock,
  through an inference profile in `us-west-2`, for the parent and every delegate.
- **Command.** `bravebot --safe --trust-workspace --accept-edits --json --max-tokens 15000000
  --model haiku -p <prompt>`, with `BRAVEBOT_HOME` set to a new directory whose settings named the
  Bedrock profile, region and model, and allowed `Bash(wc *)`. No run refused a call.
  [#3727](https://github.com/brave/bravebot/issues/3727) used bypass mode for the same purpose.
- **Prompt.** The parent made four `spawn_agent` calls in one reply (8, 8, 8 and 6 workers). Each
  worker made 6 `read_file` calls of 5 lines at offset 1000, one `search` with output `count`, 6
  reads at offset 40000, one `search` and `wc -l` on one file, and one `write_file` of one line,
  then replied `done`.
- **Files.** Six synthetic text files of 5, 10, 15, 20, 25 and 30 MB (105 MB), copied fresh for each
  run. The larger set adds five more copies of the six (630 MB in 36 files); the reads are the same
  and each `search` covers all 36 and any result files already written. Every search counted every
  match within its time limit.
- **Order.** Three runs per build and file set, alternating builds.

Every run had 30 delegates running at once, and each made 16 tool calls and 6 model requests and
wrote its result file: 480 delegate calls per run.

The columns are:

- **Turn**: seconds from starting the process to its exit.
- **Calls/min**: 480 divided by that time.
- **Call time**: seconds summed over the 480 calls, from each call's first argument or promotion
  line in `.audit.jsonl` to its `tool_result` line. The timestamps are whole seconds.
- **Longest**: the longest single call, measured the same way.
- **`file_wait_ms`**: from the session record ([SESSION-12](../specs/sessions.md#SESSION-12)). The
  build before the change does not record it.
- **Model requests** and **Tokens**: the whole turn, the parent's included.

### Results with 105 MB

| Run | Build | Turn (s) | Calls/min | Call time (s) | Longest (s) | `file_wait_ms` | Model requests | Tokens | Load |
|---|---|---|---|---|---|---|---|---|---|
| 1 | before | 25.4 | 1134 | 30 | 1 | | 187 | 3,756,931 | 35.7 |
| 1 | after | 30.3 | 950 | 18 | 1 | 0 | 187 | 3,754,624 | 26.5 |
| 2 | before | 26.6 | 1083 | 23 | 1 | | 186 | 3,730,165 | 31.8 |
| 2 | after | 25.6 | 1125 | 11 | 1 | 0 | 187 | 3,753,726 | 31.0 |
| 3 | before | 26.5 | 1087 | 32 | 1 | | 186 | 3,728,073 | 27.4 |
| 3 | after | 33.2 | 867 | 5 | 1 | 0 | 186 | 3,727,237 | 34.2 |

### Results with 630 MB

| Run | Build | Turn (s) | Calls/min | Call time (s) | Longest (s) | `file_wait_ms` | Model requests | Tokens | Load |
|---|---|---|---|---|---|---|---|---|---|
| 1 | before | 48.5 | 594 | 421 | 10 | | 191 | 3,895,786 | 58.3 |
| 1 | after | 34.6 | 832 | 69 | 2 | 0 | 186 | 3,772,721 | 82.7 |
| 2 | before | 31.7 | 909 | 136 | 4 | | 188 | 3,827,548 | 82.7 |
| 2 | after | 27.5 | 1047 | 59 | 1 | 1 | 186 | 3,774,059 | 62.4 |
| 3 | before | 34.7 | 830 | 188 | 3 | | 189 | 3,849,437 | 42.0 |
| 3 | after | 25.7 | 1121 | 34 | 1 | 0 | 187 | 3,801,751 | 37.2 |

### What the figures show

- **Call time fell in all six pairs.** The medians went from 30 s to 11 s with 105 MB, and from
  188 s to 59 s with 630 MB.
- **Turn time improved only with 630 MB.** Its median went from 34.7 s to 27.5 s (830 to 1047 calls
  a minute). With 105 MB the median went from 26.5 s to 30.3 s (1087 to 950 calls a minute), and two
  of the three runs after the change were slower than every run before it. Three runs per build do
  not separate either difference from variation in model latency and machine load.
- **`file_wait_ms` stayed near zero**: 0 ms in five runs and 1 ms in one. This alone does not show
  that no delegate waited, because the figure counts blocked time only while no model request is in
  flight ([DELEGATE-18](../specs/delegation.md#DELEGATE-18)), and with 30 delegates one nearly
  always is. The call time includes that wait.
- **The gap #3727 measured does not compare the two builds.** It is the time from a call's last
  argument, promotion or grant line to its `capability` line. Before the change a `read_file` writes
  that line inside the boundary, so its gap includes the wait to enter. Summed over the 480 calls,
  the gaps were 24, 13 and 27 s with 105 MB, and 272, 97 and 140 s with 630 MB, the longest 8 s.
  After the change `read_file`, 360 of the 480 calls, writes the line before it takes the boundary,
  so its gap no longer shows a wait. The gaps summed to 0 s in all six runs after the change.
- **These runs are much smaller than the reported turn.** #3727 records waits of up to 152 s in a
  turn of 2,793 s. Each delegate here read two 5-line windows of each file rather than paging
  through it. The median call took under a second and none took more than 10 s on either build, so
  these runs do not show what the change saves in a turn of that length.

## Limits

Shared authority coordinates a run and its delegates. It does not coordinate separate sessions,
external editors, arbitrary side effects inside programs, hostile symlink changes or crash
recovery. [TRUST-18](../specs/trust-map.md#TRUST-18) defines path naming; it does not turn names
into a physical-file identity system. Capture holds a shared lock, so a large search can delay
other captures.

These tests do not establish caller retention after failure or cancellation, manifest recovery,
or panic recovery. Test those paths at their caller and storage boundaries when changing them.
A poisoned authority declining trust is not proof that the whole caller recovered safely.
