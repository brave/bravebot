# token-bench

Compares the tokens a coding agent spends on the same tasks, with the same model and cache
settings. It runs bravebot, Claude Code, Codex and opencode headless, plus a minimal `reference` loop that
calls an OpenAI-compatible endpoint (OpenRouter by default) directly. The reference loop shows what
a plain agent costs on a route, so the difference between it and a tool is the tool's own overhead.

Standard library Python. Plots need matplotlib.

```sh
contrib/token-bench/bench.py --selftest
contrib/token-bench/bench.py list --config contrib/token-bench/contestants.example.json
contrib/token-bench/bench.py run --config my.json --repeats 3
contrib/token-bench/bench.py report contrib/token-bench/results/<file>.jsonl --plot plots/
```

`run` writes one JSON line per turn to `results/` (ignored by git) and prints the ranking when it
ends. `report` reads that file again, so a ranking and the plots can be remade without running
anything. `--only` and `--scenarios` narrow a run, and `--no-warmup` skips the unscored first call.

## What is measured

Each tool reports usage differently, so `bench.py` reduces every turn to six numbers:

| Number | Meaning |
|---|---|
| `fresh` | prompt tokens neither read from nor written to a cache |
| `cache_read` | prompt tokens served from the cache |
| `cache_write` | prompt tokens written to the cache |
| `cache_write_1h` | of `cache_write`, the tokens written for the one-hour lifetime, where the tool says (bravebot on Anthropic) and 0 otherwise |
| `output` | tokens the model wrote |
| `requests` | model calls the turn made |

The tools differ in ways that would skew the numbers if read raw. `bench.py` handles each one:

- **bravebot** `--json-stream`: `total` is prompt plus output, so `fresh` is what is left after output
  and both cache figures. A request's `input` includes its cache read and written tokens.
- **Claude Code** `--output-format json`: `input_tokens` is net of the cache. The usage is already
  summed over every request in the invocation.
- **Codex** `exec --json`: `input_tokens` includes the cached part, and a resumed turn reports the
  whole thread's running total. The turn's cost is the difference from the turn before.
- **opencode** `run --format json`: the event stream leaves out the last request's usage, so the
  session is exported afterwards and each assistant message's `tokens` are summed. `input` is net of
  the cache and reasoning tokens are counted as output. A later turn's cost is the difference from
  the totals before it. The session is deleted when its scenario ends.
- **reference**: reads `prompt_tokens_details.cached_tokens` and `cache_write_tokens`, and puts a
  cache mark on the system prompt and the last message.

The selftest runs the parsers on output captured from the real tools, with totals checked by hand.
For bravebot the row also holds `requests_detail`, a list with one `{input, output, cache_read, cache_write, cache_write_1h, delegate_depth, since_previous_request_ms}` entry per model request, read from the `request` object of each `--json-stream` `usage` event. `since_previous_request_ms` is the time from the end of the latest earlier request of the turn, a delegate's included, to the start of this one. It is a diagnostic of the spacing between requests: it does not hold how long the earlier request ran or when the missed cache entry was last touched. It is `null` for the first request of a turn.

## Cache diagnostics

`python3 contrib/token-bench/bench.py report results.jsonl --cache` reads one run file offline
and prints diagnostics instead of scores. Use a separate file for each invocation. The report
groups rows by contestant, scenario and repeat number, so appending another run with the same
repeat numbers combines their rows. The default report and plots retain their original scoring.

- A task is one repeat of a scenario. Every expected turn must occur once and pass. Prompt units
  use the run's weights below, excluding output. The report sums `prompt_cost` across all recorded
  turns, including wrong answers and partial repeats, then divides by successful tasks. The ratio
  is `n/a` with no successes. Missing costs (including old files without `prompt_cost` and errors
  without usage) make totals and ratios unavailable. The units are not dollars.
- Each attempt is grouped by the **first request of turn 1**. Cold means zero reported cache read
  with a positive input count, warm means a positive read, and unknown means no usable detail.
  Repeat order and the warm-up setting do not determine the group. Each group shows its sample
  count and nearest-rank p95 across attempt totals, including failures. With fewer than 20 samples
  this is the maximum. A missing value makes that group's corresponding p95 unavailable.
- Requests count usage events (including delegates) or reference replies, not HTTP retries.
  `~` marks a fallback to the turn's `requests` field, which may be an estimate and also enters
  the p95. Request lines show cache read as a share of input and the reported write count. These
  figures cannot identify which prefix matched. The reference loop keeps missing counters as
  `null` in request detail. A tool that converts missing counters to zero before reporting them
  makes those indistinguishable from a reported miss.
- Repeated targets count non-refused `read_file` calls with the same target string earlier in the
  repeat, including within the same turn. `multi_turn` also counts `notes.txt` separately. Missing
  read history gives `n/a`. A repeated target need not have unchanged contents or the same page.
- `configured_model` preserves the config spelling without expanding environment variables.
  `reported_model` comes from the bravebot result or final reference response. Reference request
  lines also show the response model and provider where present. None confirms an endpoint.
  Review result files before sharing them: model names can contain account identifiers.

This covers all recorded scenarios, including skill, MCP, delegate and compaction runs. The
compaction check below allows reading the value again. The trace and usage events do not identify
which request immediately followed compaction, so the report does not assign it a separate cost.
`make check-token-bench-selftest` exercises the offline fixtures in `check-scripts`. Only `run`
starts contestants and may incur charges.

## Score

A turn's cost is one number in units of an uncached input token: fresh tokens count 1, cache
reads 0.10, cache writes 1.25 (Anthropic) or 1.0 (OpenAI), and output 5 or 8. Anthropic bills a
one-hour cache write at 2x base. bravebot reports the one-hour part of each request's write as
`cache_written_1h` in the `request` object of its `--json-stream` `usage` events (CLI-24), and the
bench prices that part at `write_1h` (2.0 for Anthropic) and the rest of the write at `write`.
Anthropic's Messages API states the split (BACKEND-31), as Bedrock's `cacheDetails` does, so a
bravebot run on OpenRouter or Brave's gateway reports 0 and every write on those routes is weighted
at 1.25x, which undercounts a one-hour write there. Claude Code, Codex and opencode report no split, so their writes are weighted
at `write`. A contestant can choose a profile or state its own numbers with
`"weights": {"write": 1.25, "write_1h": 2.0, "read": 0.1, "output": 5}`, and a table with no `write_1h`
prices every write at `write`. These are list-price ratios, so change them if the prices you pay differ.

For each scenario, the cheapest contestant that solved it in every repeat scores 100, and the others
score `100 * best / cost`. A contestant that failed any repeat is scaled down by its success rate,
so a cheap wrong answer cannot win. A contestant's score is the mean over scenarios, and each
category (overhead, tools, cache, delegates, compaction, output, resume, skills, configured, modes,
edits, retries, system_prompt) has its own mean. Costs are medians over repeats.

The three `retries` scenarios are in their category's mean and are left out of the overall score. They
run only for a contestant with `fake_endpoint`, against a model that answers with a fixed key, so the
cost that ranks them is mostly the tool's own fixed prompt, which is far larger for bravebot than for
the reference loop. Counting them would move the standings by that prompt, which says nothing about
what a retry did. A contestant that ran only retry scenarios has no overall score, shows `nan`, and ranks last.
Read retries from the retry cost lines.

## Scenarios

| Scenario | Category | Measures |
|---|---|---|
| `hello` | overhead | the fixed cost of the system prompt and tool schemas |
| `read_count` | tools | a few file reads and a sum |
| `fix_bug` | tools | reading a failing script, an edit and a re-run, checked by running the test |
| `find_symbol` | tools | searching forty files for one definition |
| `multi_turn` | cache | five turns over one conversation, and how much of each is read from the cache |
| `sysprompt_short`, `sysprompt_long` | system_prompt | the effect of 10 and 150 added rules |
| `delegate_fanout` | delegates | four delegates started in one turn, each reading one file |
| `delegate_serial` | delegates | three turns over one conversation, each starting one delegate |
| `delegate_nested` | delegates | one turn that starts a delegate, which starts a delegate of its own to read a file |
| `compaction_recall` | compaction | eight turns that each read a file of about 6,500 characters under a context budget the conversation passes, then a turn that asks for a value only the first file held |
| `large_output` | output | finding one value in a log of 2,600 lines whose `key:` line is past the first page of a read |
| `resume_warm` | resume | two turns over one conversation with no wait between them |
| `resume_after_gap` | resume | the turns of `resume_warm` with a wait longer than the prompt cache lifetime before the second |
| `configured_hello` | configured | one trivial turn with eight skills and eight MCP tool schemas loaded, without `--safe` |
| `skill_load` | skills | a turn that calls `load_skill` for a skill of about five thousand characters, then a turn about its text |
| `skill_inline` | skills | the turns of `skill_load` with the values in the prompt and no skill loaded |
| `plain_copy` | modes | copying one file to another in a plain turn, checked on the files |
| `goal_copy` | modes | the task of `plain_copy` as a `bravebot --goal` run |
| `manifest_copy` | modes | the task of `plain_copy` as a `bravebot --mode manifest` run |
| `refactor_rename` | edits | renaming a function across four modules and a notes file, checked by running the project's test script |
| `retry_baseline` | retries | reading a file and answering from it against the bench's own endpoint, with no failure |
| `retry_429` | retries | the task of `retry_baseline`, with the endpoint answering the answering request with HTTP 429 once |
| `retry_stream` | retries | the task of `retry_baseline`, with the endpoint closing the connection part way through the answering reply once |

The `delegates` scenarios measure what a session spends when it starts sub-agents: the delegates'
own prompts, how much of them is read from the cache, and what the parent's next request reads
after a delegate returns. For bravebot the `--json` totals include every delegate's usage, so the
figures are the whole session's. A delegate has its own conversation, so the `cache_write` and
`cache_read` columns on `delegate_fanout` show whether four delegates started together read a
prefix that is already cached or each write their own.

bravebot reports the delegates a turn started in the `delegates` field of its `--json` result object
(CLI-12), and a turn that asks for delegates fails when fewer were started, so a contestant cannot win by
doing the work inline. The other tools do not
report their sub-agents in a form `bench.py` reads, so they are judged on the reply alone and
their delegate count shows as 0. Their totals may or may not include sub-agent usage, so compare
the `delegates` category across tools only after checking that, and that holds for `delegate_nested`
as much as for the other two. A contestant is a tool and a model
route, so the delegate scenarios run once per route, and the `delegates` figure of each contestant
shows what delegates cost on that route.

`delegate_nested` asks for a delegate that starts a delegate of its own, and only the inner one is told
to read `deep.txt`. The turn is solved for bravebot only when two checks hold besides the reply having the
key. The `delegates` field of `--json` counts every delegate the run started at every level (CLI-12,
`crates/cli/src/progress.rs` `delegate_started`), and it has to be at least two. The field carries no
depth, so the nesting is read from the `--trace` trail, which `bench.py` adds to the command of this
scenario and reads from stderr (CLI-5): a delegate that a delegate started has a number with a dot in it,
and the trail line `ok      d1 delegate: d1.1 is a ...` names it (DELEGATE-13). The turn has to show at
least one such delegate, so two sibling delegates do not pass. The scenario has not been run against a
live model. A tool that does not
report delegates or a trail is judged on the reply, which only the inner delegate's file holds.

### Compaction, large output and resume after the cache expired

These three measure what the `multi_turn` scenario does not: a conversation that is shortened, a tool
result larger than one page, and a turn that finds the prompt cache expired.

`compaction_recall` runs only for bravebot. Its eight first turns each read one of eight files of 150
lines and reply with the line count, which only a read gives. The scenario sets
`BRAVEBOT_CONTEXT_BUDGET` to 12,000 tokens for its commands, a budget a set value keeps over the one the
endpoint advertises (COMPACT-9). The budget is meant to be passed while the files are read, so that a
compaction is made once a cut that gives up more than it keeps exists (COMPACT-8, COMPACT-5). The
last turn asks for the value on the `key:` line of `big_1.txt`, which no reply holds, so the answer
comes from a summary that kept it or from reading the file again, and a tool that lost it fails. The
cache columns of the last turn show what the compaction cost (COMPACT-12). `bravebot --json` does not
report a compaction, but the `--trace` trail does (COMPACT-10, `record_compaction`), so `bench.py` adds
`--trace` to the commands of this scenario and reads stderr (CLI-5). The last turn fails unless the
trail of the conversation so far holds a line `ok      compact: round <n>: <k> message(s) summarised, ...`
of the turn itself, so a tool that never compacted does not pass. A delegate's own compaction line starts
with its number and is not counted.

The file sizes and the budget are set so that the compaction check can pass against the bench's own
endpoint, whose stand-in model reads the file it is asked about and answers from the result. Old tool
results are dropped before a summary is asked for (COMPACT-18), and when that leaves the context under
the budget no summary is made. Against that endpoint, four files of 451 lines (about 19,000 characters
each) make no summary at a budget of 20,000 tokens, and eight such files make none at 15,000 or 20,000,
so a check for a compaction would fail every run. Eight files of 150 lines at 12,000 tokens make three
summaries before the last turn, and the last turn is answered by reading `big_1.txt` again, since the
stand-in summary holds no key. This holds for the bench's stand-in endpoint only. Whether a real model,
whose requests are larger and whose replies differ, compacts at this budget is not verified. If it does
not, the last turn fails for that model, and the budget or the file count has to change. The
12,000 token budget is an unmeasured choice that a real model may need changed.

`large_output` has `large.log` of 2,600 lines with the `key:` line at line 2,400. A read returns 2,000
lines and at most 100,000 characters (READ-2), and a line of this log is about 57 characters, so the
page ends near line 1,750 and the key line is past it, and only a tool that
pages on, searches or runs a program gets the value. The check is the reply, and the key is nowhere
else. It runs for every tool.

`resume_after_gap` and `resume_warm` have the same two turns over one conversation, a read of
`notes.txt` and a question about one of its values. Before the second turn, `resume_after_gap` waits
`resume_gap` seconds, 330 unless the contestant sets another, which is more than the five minutes an
Anthropic prompt cache holds, so the second request finds the cache expired. The wait is a setting and
is made through one function that the selftest replaces, so the selftest does not wait. A run of
`resume_after_gap` therefore takes `resume_gap` seconds longer than the same run of `resume_warm`, 330 s
for each repeat of each contestant that does not set another gap. The wait is recorded as `gap_s` on the
turn that followed it and is not in that turn's wall time. The report
prints the second turn of each against the other:

```
resume after the cache expired: turn 2 of resume_after_gap against turn 2 of resume_warm (the wait is not in the wall time)
  bravebot-anthropic: turn 2 after a 330 s wait against none: cache read <n> against <m>, cache write ...
```

A route whose cache lasts longer than the wait shows no difference. Codex does not report cache writes,
so its write figure stays 0. These three scenarios and their prompts have not been run against a live
model, and whether `compaction_recall` compacts with a live model is not verified.

Every scenario has a check on the result, so a tool that spends nothing by not doing the work
fails. Add a scenario by adding a `Scenario` to `scenarios()`.

### Configuration, MCP tools and skills

The other scenarios run with `--safe`, so they leave out what a person's own setup adds to every
request. Three scenarios run with that setup instead. A scenario with a `home` function writes a
fresh state directory under the temporary directory and runs the contestant with `BRAVEBOT_HOME` set
to it, so the person's own `~/.bravebot` is never read. The directory holds skills, an `mcp.json`
declaring one stdio server, and a `settings.json` that requests it. The server is
`fixtures/stub_mcp_server.py`, a standard library program that offers eight tools. A run without
`--safe` and with permission checks off starts it without a question, so the tool schemas are in
every request.

Bravebot starts a stdio server confined, with permission checks off as well, and starts none it cannot
confine (MCP-3, SERVERS-10 and SERVERS-13 in `docs/specs/mcp-servers.md`). The confinement gives no
developer directory, so on macOS a server whose program is a `/usr/bin` shim such as `python3` does
not start. `_setup_configured_home` therefore declares the real path of the interpreter that runs
`bench.py` and lists the script under `reads`. That the stub server starts under this confinement is
not verified, because no run of these scenarios has started it through bravebot. If it does not start,
`configured_hello` fails, since the reply cannot name `ledger_probe`.

A contestant takes part in these scenarios when it has `"configured": true`. It has to be bravebot
and must not pass `--safe`, and it runs only these scenarios and none of the ones that run with `--safe`.
`"baseline"` names the `--safe` contestant of the same model and route, and the report prints the
difference between the two:

```
configured overhead: configured_hello minus the --safe baseline's hello (includes the longer question)
  bravebot-anthropic-configured: prompt <n> against <m> for bravebot-anthropic hello, so skills and MCP tools add <n-m> prompt tokens and ...
```

The `configured_hello` question is longer than the `hello` question, so the difference includes a
few dozen tokens of question. The line says so when the configured run is not larger than the `--safe`
run, which means the configuration was not loaded. `configured_hello` is solved only when the reply
states how many skills the overview counts and names a tool only the stand-in server has.

The contestant's `args` has to say where its credentials come from, since the fixture directory has
none. `bravebot-anthropic-configured` in the example file reads a settings file named by
`BENCH_ANTHROPIC_SETTINGS`, with a provider block that names the key variable:

```json
{"provider": {"anthropic": {"env": ["ANTHROPIC_API_KEY"]}}}
```

The example config passes such a file with `--settings` together with `--safe`. CLI-22 says `--safe`
keeps what the command line names, `--settings` included, and leaves sign-in, the model and the
permission rules as they are without the flag. `--safe` calls `bravebot_core::safe::engage()`
(`crates/cli/src/main.rs`), and `crates/config` does not read that flag. That `--safe` keeps the
provider block of a `--settings` file is read from the spec and the code and is not verified by a run.
No test passes a provider block through `--settings` with `--safe`.

`skill_load` has two turns. The first asks the model to load a skill, and the second asks about a
value that is only in the skill, so a model that did not load it cannot answer either. The columns of
the second turn show whether the load left the cached prefix as it was: a `cache_write` close to
the size of the skill on turn 2 means the loaded text moved the prefix, and a `cache_read` that
covers the loaded text means it did not. `skill_inline` runs the same turns with the two values in the
prompts, so `loading adds` in the report is the first turn's prompt with the load minus the prompt
without it, and also shows the extra requests the load costs. bravebot reports its calls, and a turn
that has to load the skill fails when no `load_skill` call for it was made, so a contestant cannot win
by guessing. The other tools have no such skills or MCP servers to load, so they do not run any of the
three scenarios and have no figure for them. `configured_hello`, `skill_load`, `skill_inline` and their
prompts have not been run against a live model.

### Goal runs and manifest runs

`goal_copy` and `manifest_copy` give bravebot the task of `plain_copy` with the same fixture and the same
prompt, so the three differ only in how the run is made. `--goal` makes the run check a condition
after each round and send the work back until it holds. `--mode manifest` plans every step before
reading anything and then runs the plan. The report prints each against `plain_copy` of the same
contestant:

```
goal and manifest runs against the same task as a plain turn (plain_copy)
  bravebot-anthropic: goal_copy prompt <n> against <m>, cost <n> against <m> (<difference>), requests ...
```

The scenarios add `--goal <condition>` or `--mode manifest` themselves, and the plan question of a
manifest run is answered by the `--dangerously-skip-permissions` that every bravebot run has
(manifest.md MANIFEST-10). `--incognito` is kept on both, since neither mode refuses it
(`manifest_conflict` and the limit checks in `crates/cli/src/invocation.rs` refuse `--agent`,
`--advisor`, `--output-schema`, `--tools`, `--system-prompt`, `--append-system-prompt`, `--resume`,
`--continue`, `--max-rounds`, `--max-tokens` and `--max-seconds`). A contestant whose `args` has one of those is not run
on the two scenarios and still runs `plain_copy`. A goal run and a manifest run write the same `--json`
object as a plain turn, built from the same call list in `crates/cli/src/main.rs`, with `steps` and
`tokens` covering every round and check of a goal run. A manifest run names no session. Its calls are
the plan's steps, and its `steps` is the plan's length.

The plan a manifest run needs for this task reads `source.txt` into a slot and writes that slot to
`copy.txt`, with no transform between them. In a plan, a transform's answer can be written only back
to the file it was given. PROC-6 also allows a new file in the session's scratch directory for an
answer about references that are no file, and a plan names only workspace paths, so a plan that puts a
transform in the copy is refused at the write.

The check reads the workspace: `copy.txt` has to hold the content of `source.txt`, and `source.txt`
has to be unchanged, whatever the reply says. The other tools have no goal or manifest mode, so
they run `plain_copy` only, and their figure is the baseline. They are not scored as failures on the
other two. The goal run adds the judge's checks to the cost, and a manifest run plans in two
requests, so compare them with the plain turn by the lines above. These
scenarios and their prompts have not been run against a live model.

### Multi-file edits

`refactor_rename` asks for a function to be renamed in its definition, in three callers and in a
notes file, with a test script that already uses the new name. The check runs `test_shop.py` and
requires that it was not edited, that no file still names the old function and that every file now
names the new one, so an alias that keeps the old name fails.

The report prints, for each contestant, how many calls of each tool the turn made and how many
`read_file` calls named a file that an earlier call had already read:

```
refactor_rename: calls per tool (median over repeats), so edit_file against write_file shows how the edits were sent, ...
  bravebot-anthropic     edit_file <n>, read_file <n>, run <n>; reads of a file already read <n>
```

The `output`, `tool_calls` and `requests` columns show the rest of how the edits were sent: a tool
that rewrites whole files with `write_file` has far more `output` than one that sends `edit_file`
edits. Only bravebot reports its calls with their targets. The other tools show their call count and
say that per-tool counts and re-reads are not shown, and they are judged on the result of the test
script alone. This scenario and its prompt have not been run against a live model.

### Retried and interrupted requests

A retry after an HTTP 429 or after a reply that was cut off sends the whole prompt again, and a tool
that resends more than it has to pays for it. `retry_baseline`, `retry_429` and `retry_stream` measure
that. They have one fixture (`notes.txt`, with one `key:` line among filler) and one prompt that asks
for the value on that line, so the three differ only in what the endpoint does.

The contestant talks to an endpoint that `bench.py` starts for the run, on loopback. No real
service is called. The endpoint's model asks to read `notes.txt` (chat request 1) and answers with the key it
finds in the tool result of the next request (chat request 2). It fails chat request 2 once:

| Scenario | What the endpoint does to request 2 |
|---|---|
| `retry_baseline` | answers it |
| `retry_429` | answers HTTP 429 with `Retry-After: 1`, then answers the request when it is sent again |
| `retry_stream` | sends the status line, the headers and the start of the reply, then closes the connection before the reply ends, then answers the request when it is sent again |

Only the first failure is injected, so a tool that sends the request a third time gets an answer. The
endpoint counts the chat requests it receives and the bytes of their bodies, and notes whether the
request after the failure was byte for byte the one that failed. A run is solved only when the reply
is the key, the failure was injected (for the failing scenarios) or was not (for the baseline), and the
tool sent a request after the failed one. A tool that answers from the file without asking the
endpoint is not solved, and a failing run that the endpoint never failed is not solved.

**What retry cost is.** The report prints, for each contestant, each failing scenario against its
baseline, as medians over the repeats:

```
retry cost: a run with one request failed once, minus the run with no failure (extra requests and prompt bytes are counted by the fake endpoint)
  bravebot-fake-endpoint: retry_429 extra requests +<n> (<a> against <b>), extra prompt bytes seen by the endpoint +<n> (...), extra cost +<n> units, extra wall +<s> s, failure injected in <k> of <m> runs, request sent again unchanged in <j>, solved <p>%
```

- **Extra requests** are the chat requests the endpoint received beyond the baseline's. This is the
  count that a retry adds, taken from the endpoint. What the tool reports is not used for it.
- **Extra prompt bytes** are the request body bytes the endpoint received beyond the baseline's. This
  is the prompt sent again, and it is the figure that tells a tool that resends the whole conversation
  from one that does not. Bytes stand in for tokens because the endpoint reports no cache and a
  failed request reports no usage.
- **Extra cost** is the difference of the cost units of the usage the tool reported. A 429 and a cut
  reply bill nothing, so this is expected to be near zero for both, and the endpoint's usage is the size
  of the request in bytes over four. The figure is there to show whether a tool bills the failed
  attempt, which it would if it counted the request it sent.
- **Extra wall** is the difference in seconds, which is the time the tool waited before it sent the
  request again.

The cost units in the ranking are the whole run's, so they include the tool's fixed prompt, which is
far larger for bravebot than for the reference loop. Compare the tools by the retry cost lines.

**Which tools run it.** Only a contestant with `"fake_endpoint": true` runs these scenarios, and it
runs nothing else. Two tools can have it:

- **bravebot** gets a state directory under the temporary directory (`BRAVEBOT_HOME`) with a
  `settings.json` holding a provider entry named `bench` with `options.baseURL` set to the endpoint and
  no credential, `--safe`, and the model `bench/bench-model`. `BRAVE_AI_CHAT_ENDPOINT` points at the
  same address with dummy Brave credentials, so no request leaves the machine. The gateway client speaks
  streamed chat completions, so the endpoint answers a request with `stream: true` as server-sent frames
  ending in `[DONE]`, with the usage on the frame that carries `finish_reason`.
- **reference** gets the endpoint as its `base_url`. It sends requests that are not streamed, so the
  endpoint answers those as one JSON body.

Claude Code, Codex and opencode cannot be pointed at an endpoint of the bench's own, since each takes
its route from its own settings. They are left out of these scenarios: `run` prints `left out: <name>
on <scenario>` for each, they have no row, and they are not counted as failed. A config that gives
them `fake_endpoint` is refused when it is read.

**What bravebot does.** A 429 that carries `Retry-After: 1` is sent again after a wait of that second,
and the endpoint sees one more request (`ATTEMPTS` in `crates/aichat/src/lib.rs`, 3 requests in all;
`pause_after_failure` in the same file, the wait asked for or the doubling from one second, whichever
is longer; `drive` in `crates/aichat/src/call.rs` runs the retry and waits through `pace.wait`). A 429
with no `Retry-After` is on a longer schedule (`RATE_LIMIT_ATTEMPTS`, 6 requests, the first wait 8
seconds, BACKEND-54), so the endpoint always sends the header and the run does not wait 8 seconds. A
reply cut off after it began is `ChatError::Incomplete` (`stopped_part_way` for a failed read, and the
`accumulated.ended()` check in `stream_once` for a stream that ended with no finish frame), is sent
again from the start (`worth_another_attempt`, held to the same count, BACKEND-55), and what had
arrived is dropped. The failed attempt's usage is added to the call's total only if the
service reported it, which the cut reply does not. `maxRetries` in the provider entry changes the
count, and `bench.py` leaves it unstated.

**What the reference loop does.** It sends a request again after a transport failure, a body that is
not JSON or the statuses 408, 429, 500, 502, 503 and 504, at most `retries` times (default 2, so three
requests in all, as bravebot's count). The wait before retry n is `retry_wait` seconds (default 1)
doubled for each retry after the first and held at a minute, or the whole seconds a 429's `Retry-After`
asked for if that is longer. A wait asked for beyond two minutes is not taken and the request fails.
Any other status ends the request. `retries` and `retry_wait` are contestant fields, and the wait is
made through one function that the selftest replaces, so the selftest does not sleep. This applies to
every scenario of the reference contestant, and for a run in which no request fails it sends the same
requests as a loop with no retry.

The scenarios were run once, offline, against a bravebot binary that was already built (`bravebot
0.23.0 (afa31023c)`, not built from this branch) and the reference loop, with no credentials. That run
is not an artifact of this branch and the selftest does not repeat it. The selftest covers the same
behaviour with stand-ins for the tools and the endpoint. No figure from that run is recorded here. The
scenarios have not been run against a live model or service.

## Comparing models and routes

A contestant is a tool and a model, so the same tool can appear several times. Sonnet 5.5 on
Bedrock against the Anthropic gateway or OpenRouter is a few entries:

```json
{"contestants": [
  {"name": "bravebot-bedrock",    "tool": "bravebot", "model": "${BENCH_BEDROCK_MODEL}",
   "args": ["--safe", "--settings", "${BENCH_BRAVEBOT_SETTINGS}"]},
  {"name": "bravebot-anthropic",  "tool": "bravebot", "model": "anthropic/claude-sonnet-5-5", "args": ["--safe"]},
  {"name": "opencode-bedrock",    "tool": "opencode", "model": "amazon-bedrock/${BENCH_BEDROCK_MODEL}",
   "env": {"OPENCODE_CONFIG": "${BENCH_OPENCODE_CONFIG}"}},
  {"name": "claude-bedrock",      "tool": "claude",   "args": ["--bare"]},
  {"name": "ref-openrouter",      "tool": "reference", "model": "anthropic/claude-sonnet-4.5"}
]}
```

Fields: `name`, `tool` (`bravebot`, `claude`, `codex`, `opencode`, `reference`), `model` (passed as
`--model`, or `-m` for opencode and codex), `args` (extra flags), `env` (extra environment), `bin`,
`timeout`, `weights`, `versus` (see below) and `resume_gap` (seconds `resume_after_gap` waits, default
330). `${VAR}` is expanded in `model`, `args` and `env`, and `${BENCH_DIR}` is this
directory. The `reference` tool also takes `base_url`, `key_env`, `retries` and `retry_wait`. A
bravebot or reference contestant with `fake_endpoint: true` runs the retry scenarios and only those.

For a fair comparison on a model, give every contestant the same underlying model and route.
`model` for bravebot is `anthropic/<model>` for the Anthropic gateway, `openrouter/<model>` for
OpenRouter, a Brave roster name, or a Bedrock inference-profile ARN. A bravebot run with no `model`
uses whatever `/model` chose, which is not necessarily the route the other contestants use. Claude
Code takes its route from its own settings, and `bench.py` does not change it. Check each result's
reply model (bravebot `--json` has a `model` field) before comparing the numbers.

### Comparing two routes

A contestant with `"versus": "<other contestant>"` is compared with that contestant by the report. In
`contestants.example.json`, `bravebot-brave` and `bravebot-openrouter`, both OpenAI-compatible routes,
name `bravebot-anthropic`, a native route, so a run with those three contestants prints:

```
route comparison: the median cost of a contestant over its `versus` contestant, and each delegate scenario's gap against the multi_turn gap (#4524)
  bravebot-brave against bravebot-anthropic: cost of multi_turn +<n>%, delegate_fanout +<n>%, delegate_serial +<n>%, delegate_nested +<n>%
  bravebot-anthropic against bravebot-brave: cost of multi_turn <n>%, delegate_fanout <n>%, ...
  bravebot-brave on delegate_fanout: the gap, +<n>%, is larger than | smaller than | about the same as the multi_turn gap, +<n>%
```

Each pair is printed in both directions, since a route that costs 30% more than the other is the
other costing 23% less. A delegate scenario's gap is called about the same as the `multi_turn` gap when
the two are within 5 percentage points of each other, and larger or smaller otherwise. A scenario that
either route did not solve every time is marked, because its cost is then of a run that did not do the
work. The `versus` name has to be another contestant in the same file, which `load_config` checks. The
contestants of a pair need the same model on different routes, or the gap measures the model.

To measure delegates on two routes, give the pair credentials and run
`bench.py run --config my.json --only bravebot-anthropic,bravebot-brave --scenarios multi_turn,delegate_fanout,delegate_serial,delegate_nested --repeats 5`
then read the route comparison lines of its output, or of `bench.py report` on the results file. #4524
measured a `multi_turn` gap of +30% on build `afa31023c`. On 2026-12-08, with the change that marks the
answer the previous turn ended in, one run of three repeats on `bravebot 0.25.0` (`c2134d041`)
measured +4% on OpenRouter and +5% on Brave (see Known limits), so read the delegate gaps against
the `multi_turn` gap of the same run, not against 30%.

### Bedrock

An inference-profile ARN holds an account id, so it is set in the environment and in two settings
files that stay outside the repository:

- `BENCH_BEDROCK_MODEL` is the profile ARN of the model to compare. `aws bedrock
  get-inference-profile` names the model behind a profile, and the profile has to be the same model
  for every contestant. A profile for a different model measures the model.
- `BENCH_BRAVEBOT_SETTINGS` is a bravebot settings file that names the profile under
  `provider.amazon-bedrock.models`, so bravebot offers it, with the region and profile in
  `options` (see the bravebot Bedrock page).
- `BENCH_OPENCODE_CONFIG` is an opencode config with the same block, which is the format bravebot's
  provider block copies:

```json
{"provider": {"amazon-bedrock": {
  "options": {"region": "us-west-2", "profile": "<aws profile>"},
  "models": {"<profile ARN>": {"name": "bench", "limit": {"context": 200000, "output": 8192}}}}}}
```

opencode signs with the AWS profile, so a current `aws sso login` for that profile is needed (set
`AWS_PROFILE` to its name). An expired session ends the first turn with a `provider.auth` error
that the benchmark records.

## Fairness

The benchmark controls these, and each can change a result:

- **Working directory.** Each `bench.py run` creates a private temporary directory so overlapping
  invocations cannot delete each other's fixtures. Within one invocation, each scenario uses the
  same workspace and fixture home paths across warm-up, contestants and repeats. Tools include
  paths in the system prompt, so separate invocations can have different cached prefixes.
- **Configuration loaded.** `--safe` (bravebot) and `--bare` (Claude Code) skip user instructions,
  skills, hooks and MCP servers, so a result reflects the tool and not one machine's setup. The
  scenarios in [Configuration, MCP tools and skills](#configuration-mcp-tools-and-skills) run
  bravebot without `--safe`, in a fixture state directory, and the report gives the difference from
  the `--safe` figure. That is the standard way to measure a person's setup. Claude Code, Codex and
  opencode have no such contestant.
- **Warm-up.** Each contestant makes one unscored call first so the static prefix is already
  cached for the others to read.
- **Permissions.** Tools run with permission checks off, in a temporary directory.

## Known limits

- Within one `bravebot -p` invocation and across invocations, bravebot reads about 99% of its
  prompt from the cache on Sonnet 5.5 (Bedrock, the Anthropic API, OpenRouter and Brave). Before
  the session's scratch path moved out of the system prompt (#4513) a new process wrote the whole
  prefix again, so results from builds older than that commit are not comparable.
- Routes differ in cost on multi-turn tool conversations. Brave's gateway and OpenRouter take the
  OpenAI-compatible request body, and `multi_turn` costs more there than on the Anthropic API,
  which takes a native body. The other scenarios agreed within 1% when this was measured. #4524
  measured +30% on build `afa31023c` (Sonnet 5.5, three repeats: Bedrock 24,448 and the Anthropic
  API 24,869 against Brave 31,692 and OpenRouter 32,440). After the change that marks the answer the
  previous turn ended in, one run of three repeats on 2026-12-08 (`bravebot 0.25.0`, `c2134d041`,
  modified, `--safe`, Sonnet 5.5) gave a median cost of 14,194 on the Anthropic API, 14,757 on
  OpenRouter (+4%) and 14,946 on Brave (+5%). The two builds have different prompt sizes, so the
  percentages are not comparable except as +30% before and +4% and +5% after. No run of the code
  before the change was made on the later build, and Bedrock was not run. Later turns on the
  OpenAI-compatible routes read 14,535 to 14,775 tokens and wrote 292 to 296 on turns 2 to 4, against
  299 to 537 written on the native route. The turn that makes the tool call still carries about 1,640
  fresh tokens against 6 on the native route, because a `tool` message cannot carry a mark, and the
  turn after the first answer writes the whole conversation once (1,813 to 1,995 tokens against 181).
  The measurement and what was tried are in #4524.
- Delegates show a smaller route difference than `multi_turn`. Measured on 2026-12-08 with bravebot
  0.25.0 (`b86044dd9`), `--safe`, five repeats of `multi_turn`, `delegate_fanout`, `delegate_serial` and
  `delegate_nested`, every repeat solved. The native route was Sonnet 5.5 on Bedrock
  (`anthropic.claude-sonnet-5-5`, through an application inference profile) and the OpenAI-compatible
  route was Brave's gateway with `claude-3-sonnet`, which Brave's roster lists as "Claude 5.5 Sonnet".
  Median cost units, Brave against Bedrock:

  | Scenario | Bedrock | Brave gateway | Brave against Bedrock |
  |---|---|---|---|
  | `multi_turn` | 13,590 | 20,820 | +53% |
  | `delegate_fanout` | 39,705 | 38,018 | -4% |
  | `delegate_serial` | 44,550 | 42,705 | -4% |
  | `delegate_nested` | 21,552 | 23,139 | +7% |

  The report calls each delegate gap smaller than the `multi_turn` gap. The `multi_turn` gap is +53%
  on this pair, which is not comparable with the figures of #4524 above (+30% before its change, +4% and
  +5% after it) because the pair and the build differ, so the delegate gaps are read against +53%. In `multi_turn` the
  Bedrock turns after the first read 14,582 prompt tokens and write 181 to 537, and the gateway turns
  read 12,946 and write 1,814 to 2,167, so the gateway pays the write price for about 1,600 tokens of
  the conversation on every turn and Bedrock reads them. The delegate scenarios are dominated by
  prefix reads that are the same on both routes (a delegate's first request read 12,750 to 12,772 of the
  parent's prefix on both), and the gateway's delegate requests that continue after a tool result
  write nothing and send those tokens fresh, which costs 1.0 against 1.25 for a write.

  This is one model pair and five repeats, so each figure is a median of five runs. The two routes
  are the same model by name only: the Brave roster lists `claude-3-sonnet` as "Claude 5.5 Sonnet",
  and the rows do not record the model that replied. Repeat 0 of each delegate scenario wrote more than
  the later repeats on both routes (the first delegate's first request read nothing and wrote the
  whole prefix of about 14,000 tokens in `delegate_serial` and `delegate_fanout`), which the medians
  hide. Results from builds before #4759, which made the tools and prompt entries one-hour entries,
  are not comparable. Compare the delegate figures across tools only after checking that each tool's
  totals include its sub-agents.
- Delegate requests in the first run above (2026-12-08, bravebot 0.25.0, Bedrock and Brave's gateway,
  five repeats, no build without the first-request wait). A delegate's first request read 12,750 to
  12,772 tokens and wrote 1,195 to 1,342 for its brief and task in every repeat but the first. In
  repeat 0 of `delegate_serial` and `delegate_fanout` the first delegate's first request read nothing
  and wrote about 14,000 tokens on both routes, 0 to 2 ms after the previous request, although the
  parent's first request had read 10,198 to 10,231 tokens of the tools entry. The three other
  delegates of `delegate_fanout` read 12,765 of it in that repeat. A delegate's cached prefix was
  12,765 to 12,772 tokens against the parent's 12,751 to 12,768, so the figures do not show that the
  delegate read the parent's entry rather than an entry an earlier delegate wrote. Each of the four
  delegates of `delegate_fanout` wrote its own 1,195 to 1,274 tokens of brief.
- The delegates' first-request wait (`FIRST_REQUEST_WAIT` in `crates/agent/src/delegate.rs`, which
  makes the delegates of one call after the first wait for the first one's first request). Measured on
  2026-12-08 on Brave's gateway only (`claude-3-sonnet`, `--safe`), comparing the build with the wait
  and a build identical to it but for `FIRST_REQUEST_WAIT` set to zero, which ends the wait at once.
  In each repeat the build with the wait ran first. Bedrock was not run.
  - Warm cache, five repeats after a smoke run: the median cost per repeat was 38,277 with the wait
    and 37,560 without in `delegate_fanout`, and 41,704 with the wait and 41,590 without in
    `delegate_serial`. The five `delegate_fanout` repeats ranged from 36,778 to 41,896 with the wait,
    so the difference is inside the spread. No request, of the parent or of a delegate, read about
    nothing and wrote the whole prefix in either build.
  - New system prompt of about 2.8k tokens with the tools entry of about 10.2k tokens already cached,
    one run per cell and no warm-up: `delegate_fanout` cost 44,512 units with the wait and 53,690
    without, so the run without the wait cost 21% more. With the wait, the first delegate wrote 3,833
    tokens and the other three read 12,835 and wrote 1,210 each. Without it, all four delegates read
    10,212 and wrote about 3,830 each. The wait therefore saved about 2.6k tokens of writes per extra
    delegate, about 3.1k cost units each and 9,178 over the three. In `delegate_serial` the two builds
    cost 47,599 and 48,335 and behaved the same, since each call has one delegate.
  - First contact of a smoke run (one repeat, 8 rows): in `delegate_fanout` the first delegate's first
    request read nothing and wrote 13,976 tokens after the parent's request just before it read
    10,198. In `delegate_serial` the parent's own first request read nothing and wrote 12,978, and the
    delegate's first request then read nothing and wrote 14,019. No wait applies to the parent. The
    build without the wait ran second in the smoke run and showed no miss, so the order of the builds
    and the wait are not told apart. The miss did not recur in the 140 requests of the later runs,
    and its cause is not found.
  - Not measured: Bedrock, other models, and the delegates of two calls that start together, since no
    scenario starts them. Each warm cell is five repeats and each cold cell is one run.
- Prompt caching through OpenRouter, `multi_turn` with one repeat per route, bravebot `--safe`
  (`bravebot-openrouter`, `bravebot-openrouter-gpt` and `bravebot-openrouter-gemini` in the example
  config). The five turns are read as "cache hit", the share of prompt tokens read from the cache:

  | Model | Cache hit | What each turn after the first shows |
  |---|---|---|
  | `anthropic/claude-haiku-5.5` | 81% | reads 31,338 tokens and writes 2,000 to 2,400 new ones |
  | `anthropic/claude-sonnet-5.5` | 79% | the same reads and writes as Haiku |
  | `openai/gpt-6.2-sol-pro` | 78% | reads about 45,500 of about 54,000 prompt tokens and writes 0 to 257 |
  | `google/gemini-3.8-flash` | not measured | every request returns HTTP 404 |

  The Claude runs read 31,338 prefix tokens on every turn after the first, so the breakpoints bravebot
  sends are honoured through OpenRouter, and the next run's first turn read the prefix the earlier
  run wrote. GPT reads most of each prompt without any figure for writes, as OpenAI caches by prefix.

  Setting `options.setCacheKey` on the `openrouter` block gave 95% on Sonnet 5.5 and 49% on GPT.
  The Sonnet figure is not an effect of the key: that run followed the run without the key on the
  same prompt, and its first turn read the prefix the earlier run had written (62,855 read, 179
  written). On GPT, turns 1 and 2 read 22,700 tokens and report the same number as written, and
  turns 3 and 4 read 23,000 with 31,600 fresh. The cause is not known. One repeat is too few to say
  that the key lowers the hit rate, so run `bravebot-openrouter-gpt` with and without the key at
  five repeats before changing the default.

  Gemini returns HTTP 404 on an account that requires zero data retention, because the body says
  `0 endpoints out of 1 requested are available matching your guardrail restrictions and data
  policy` with a `ZDR violation` reason for the one endpoint. `gemini-2.5-flash`, `gemini-2.5-pro`,
  `gemini-3.6-flash` and `gemini-3.7-flash` fail the same way. Gemini's cache figures need a key whose
  account allows the endpoint, under OpenRouter's privacy settings.
- A route that needs an account (Brave's premium gateway) fails every scenario with HTTP 401 until
  the account is set up. The benchmark records that as a failed turn.
- Brave names models by its own keys. Its roster lists Sonnet 5.5 as `claude-3-sonnet`, with access
  `premium`, and the free endpoint's `/v1/models` lists the keys without a credential.
- Cache lifetime is about five minutes on Anthropic models, so a run that spends longer between
  turns than that measures a cold cache. `resume_after_gap` does that on purpose, with a wait of
  `resume_gap` seconds.
- Codex does not report cache writes for these models, so its write cost is zero.
- opencode runs through a private server (`--standalone`) and loads its own tool set and system
  prompt, so its fixed cost reflects those defaults. It has no flag for extra system text, so the
  system-prompt scenarios give it an `AGENTS.md` in the working directory, which it reads as
  standing instructions.
- Three repeats is the default. Cache behaviour on a shared endpoint is noisy, so raise `--repeats`
  before drawing a conclusion from a small gap.
- Costs are list-price ratios, not invoices. Claude Code also reports `total_cost_usd`, which is
  recorded as `cost_usd` for comparison.
