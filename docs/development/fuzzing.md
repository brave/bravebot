# Fuzzing

A panic in code that reads text or bytes from outside bravebot ends the session, because
`[profile.release]` sets `panic = "abort"`. A release build sets no `overflow-checks`, so a sum that
overflows wraps and the function carries on with a wrong number. Unit tests use inputs somebody
wrote. The fuzz targets in `fuzz/` run the same functions on inputs a generator wrote, and on bytes
a fuzzer grew from the ones that reached new code.

## The package

`fuzz/` is a [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) package with its own
`[workspace]` table and its own `Cargo.lock`. The root manifest does not list it, so `cargo build`,
`cargo clippy --workspace`, nextest and the cross-builds never compile libFuzzer's C++. The lockfile
began as a copy of the root `Cargo.lock`, so the crates under test build at the versions that ship.
Cargo added only `libfuzzer-sys`, `arbitrary` and what they need.

| Path | Holds |
|---|---|
| `fuzz_targets/<target>.rs` | One `fuzz_target!`. Its input type derives `Arbitrary`, so the type states what the input's bytes mean. |
| `src/` | What the targets share: generators, encoders, evaluators and a counting allocator, with unit tests. |
| `dictionaries/<target>.dict` | Tokens the target's parser branches on. |
| `seeds/<target>/` | Committed inputs of at most 4 KiB, at most 100 for each target. |
| `regressions/<target>/` | Reproducers of crashes that were fixed. |

`corpus/` and `artifacts/` are where the fuzzer writes, and are not committed.

## The targets

| Target | Code | What an input is | Held to |
|---|---|---|---|
| `regex` | `agent::regex` | A pattern rendered from a syntax tree of the supported subset and a text, or raw pattern text | The engine agrees with an evaluator that reads the tree and shares no code with it, `matches` agrees with `matches_by_automaton`, a pattern over 1,000 characters or 50 groups deep is refused with the matching `PatternError`, and the answer does not depend on what the engine's buffers last held |
| `diff` | `agent::diff`, `agent::replace` | Two texts, or a text and edits that derive the second from it, or an edit | The lines a diff keeps are the same in both texts, its rows account for every line, its hunks put `before` back byte for byte, and `replace` refuses what its documentation says it refuses |
| `event_stream` | `bedrock::eventstream::FrameDecoder` | Raw bytes, or frames with correct checksums, the last of them damaged, and in either case cut into reads | Any cutting into reads gives the same events, a frame that claims an impossible size or ends in a wrong checksum is refused, a claim past 16 MiB makes the decoder allocate less than a sixteenth of that, and an undamaged stream gives the events its frames hold |
| `ws_frame` | `net::websocket::read_frame_from` | Raw bytes, or frames built from fields that need not be allowed (reserved bits, wrong masking, a fragmented or long control frame, a stated length at or past a cap), read as a client or as a server with a message cap and a count of bytes held, cut into reads | A frame is refused for a reserved bit, wrong masking, a fragmented control frame or a control frame over 125 bytes if and only if an evaluator of RFC 6455 sections 5.1, 5.2 and 5.5 says it is invalid, a claim past the frame or message cap (NET-16) is refused from its length field, the allocation stays under a sixteenth of 16 MiB, and any cutting into reads gives the same frames and the same bytes taken |
| `ws_head` | `net::websocket::read_http_head`, `check_upgrade_response` | Raw bytes, or an upgrade answer from a status and headers in varied spellings, or a head a byte either side of 32 KiB, followed by frame bytes, cut into reads | The head is the bytes to the first `\r\n\r\n` and no more is read, never over 32 KiB, an answer is accepted if and only if it has status 101, the right accept key, `Upgrade: websocket` and `Connection` listing `upgrade` (RFC 6455 section 4.1, NET-16), and any cutting into reads gives the same result |
| `sse` | `aichat::protocol::SseDecoder`, `ChatChunk`, `StreamAccumulator` | Lines of known meaning, or raw bytes, cut into reads, with a limit from a few bytes to a few kibibytes | Any cutting into reads gives the same payloads, the decoder holds no more than its limit, a line over the limit ends the decoding, and the accumulator holds what the chunks say |

`regex` and `sse` need three functions that only the targets use from outside their crates.
`Regex::matches_by_automaton` skips the literal shortcuts. `SseDecoder::with_limit` builds a decoder
with a small limit, and was private to the module that builds the default one. `SseDecoder::held`
reads how much a decoder holds. At the limit every caller gets, 16 MiB, no input a fuzzer makes
could reach the bound. All three are `#[doc(hidden)]`.

`ws_frame` and `ws_head` use `read_frame_from`, `FramePeer`, `Room`, `read_http_head` and
`check_upgrade_response` in `bravebot_net::websocket`, which are `#[doc(hidden)] pub` because the
parsers take a `Read` and need no socket. Their evaluators are in `fuzz/src/ws.rs`.

`event_stream` measures what the decoder allocates with `allocation::Counting`, which wraps the
system allocator and counts the bytes the calling thread holds. A global allocator is an `unsafe`
impl, so `fuzz/src/lib.rs` denies `unsafe_code` and the one impl allows it with a reason, while the
other modules and every target forbid it. Only the `event_stream` target registers the allocator,
so the other targets run on the system allocator. `event_stream` checks on every input that it is
registered, since a bound on a count of zero holds for anything.

## Running

The targets need a nightly toolchain with the `rust-src` component, and cargo-fuzz. `make check-fuzz`
prints the command for whichever is missing. The toolchain is named once, as `FUZZ_TOOLCHAIN` in the
`Makefile`, and the commands below read it from there. `bravebot-config`'s build script refuses to
build without credentials unless it is told a binary configured at run time is acceptable, which
the `make` targets say for themselves and a command typed here has to:

```sh
TC=$(make -s fuzz-toolchain)
export BRAVEBOT_ALLOW_UNCONFIGURED_BUILD=1
rustup toolchain install "$TC" --profile minimal -c rustfmt -c clippy -c rust-src
make fuzz-install
```

```sh
make fuzz TARGET=regex                       # one target for FUZZ_SECONDS, 20 by default
make fuzz TARGET=diff FUZZ_SECONDS=600
make check-fuzz                              # lint, build, replay, then every target for FUZZ_SECONDS
```

`make check-fuzz` runs `cargo fmt --check`, clippy with `-D warnings`, the unit tests of `fuzz/src`,
`cargo fuzz build -a` for every target, a replay of `seeds/` and `regressions/` with `-runs=0`, and
then each target. It stops at the first failure. It is not part of `make check-all` or
`make check-affected`, which run without a nightly toolchain. CI runs it in the `Fuzz build and replay`
job on a pull request where `fuzz/`, the root manifest or a crate the targets build changed, and on
every push to `main` and every tag. Each run of a target starts from a seed of its own, so one can
find a defect the code already had and fail an unrelated pull request. The job uploads
`fuzz/artifacts/` when it fails.

Targets are built with debug assertions and overflow checks (`-a`) and AddressSanitizer, so an
arithmetic site that wraps in a release build is reported when an input reaches it. Every
`cargo fuzz` command takes `-a` for the same reason: an input that an overflow check stopped does not
reproduce in a build without it. Runs use `-timeout=10 -rss_limit_mb=2048`, and `-max_len=4096`
except `diff`, which reads two texts and gets `65536`. A target that has a dictionary in
`dictionaries/` is given it.

## The weekly run

`.github/workflows/fuzz.yml` runs each target for an hour every Wednesday on the default branch,
and on `workflow_dispatch`, which takes a `target` and 1 to 300 `minutes`. A pull request that
changes the file runs the first target for one minute, so that its steps run before the file is on
the default branch. Each target is a leg of its own, taken from `FUZZ_TARGETS` in the `Makefile`.
A leg restores the corpus the last run saved from `actions/cache`, runs the target with `make fuzz`,
reduces the corpus with `make fuzz-cmin` and saves it, also when the target stopped on a crash.
Only this workflow saves a corpus. The repository's caches share a 10 GB allowance, so the leg
prints the size of the corpus and fails above 50 MB, and then saves nothing.

GitHub deletes a cache entry that was not read for seven days, and a leg saves its entry about an
hour after it starts, so a run that starts more than about an hour later than the one before it
finds no corpus. The leg then warns that it starts from the seeds.

A crash, a timeout or an out-of-memory stop uploads `fuzz/artifacts/<target>/` as a workflow
artifact kept for 30 days and fails the leg. The workflow files no issue. A person reads each
failed run and files it as the section below says. The repository is public, so the log of a
failed run prints the input that stopped the target and the artifact holds it, and anyone can read
both until the run is deleted. Report a crash that may be a vulnerability through HackerOne
([SECURITY.md](../../.github/SECURITY.md)), and a maintainer can delete the run.

## The lockfile

`fuzz/Cargo.lock` began as a copy of the root `Cargo.lock`, so the crates under test build at the
versions that ship. It does not follow the root lock on its own. `make bump-version` refreshes the
version of each bravebot crate in it. `make check-deps` reads this lockfile too, so an advisory
fixed in the root lock fails the dependency policy for this graph until this one is brought up to
date. After a dependency in the root lock changes, bring it up to the root lock again:

```sh
cp Cargo.lock fuzz/Cargo.lock
cargo metadata --manifest-path fuzz/Cargo.toml --format-version 1 > /dev/null
```

Cargo keeps every version the copy names and adds only what the fuzz package needs.

## Adding a target

1. Write `fuzz_targets/<target>.rs` with an input type that derives `Arbitrary`. Put a generator,
   an encoder or an evaluator that more than one target would use in `src/`, with unit tests that
   state what it must produce, since a wrong evaluator reports a defect in code that is right.
2. Add a `[[bin]]` entry to `fuzz/Cargo.toml` with `test = false`, `doc = false` and `bench = false`,
   and add the target to `FUZZ_TARGETS` in the `Makefile`. `make` refuses to run while the two
   lists differ.
3. State the properties from the code's documentation, a spec clause, or a type's contract, and name
   which one each assertion comes from. An assertion that restates the implementation finds nothing.
4. Add `dictionaries/<target>.dict` where the target reads text with tokens the parser branches on.
5. Create `seeds/<target>/` and `regressions/<target>/` (with an empty `.gitkeep`, since git keeps no
   empty directory), and put seeds in `seeds/<target>/`.
6. Run each assertion's fault: change the code under test so the property is false, and check that
   the target stops. A property that no input can fail is not checked by running the target for longer.

## Seeds and the corpus

A grown corpus holds many inputs that reach the same code. Reduce it before promoting any of it:

```sh
make fuzz-cmin TARGET=regex                   # keeps the inputs that each reach something new
```

Keep at most 100 inputs of at most 4 KiB for a target, choosing the ones that between them reach the
most code, and put them in `seeds/<target>/`. `make check-fuzz` replays what is there. The encoding
of an input type that derives `Arbitrary` is not one to write by hand, so seeds come from a corpus.

`cargo +$TC fuzz coverage -a <target>` writes coverage data that `llvm-cov` reads, from the
toolchain's `llvm-tools` component (`rustup component add llvm-tools --toolchain "$TC"`). Use it to
see whether a target reaches the code it was written for, such as the parsing past the prelude
checksum in `event_stream`, or the automaton in `regex`.

## When a target finds something

1. Reproduce with `cargo +$TC fuzz run -a <target> <artifact>` and reduce with
   `cargo +$TC fuzz tmin -a <target> <artifact>`.
2. Fix it with a unit test in the crate that owns the code, which fails before the fix
   ([best-practices/tests.md](../best-practices/tests.md#TS-003)), so the case runs on every platform
   CI covers. Add the reproducer to `regressions/<target>/`.
3. File it with the [issue-poster](../../agents/agents/issue-poster.md) definition, as a `bug` with
   the area of the code. The issue names the target and the first frames of the trace. Where the
   input steered an effect or reached a context closed to it, the finding is about the guarantee and
   takes `security`, `needs-security-review` and a `severity`
   ([labelling-issues.md](labelling-issues.md#security)), and goes through HackerOne
   ([SECURITY.md](../../.github/SECURITY.md)) without the reproducer attached. Attach the reproducer to
   any other.
4. A timeout or an out-of-memory stop is a finding. A failed property is a finding against the
   documentation or clause it came from. Where the property was wrong, correct it in the harness
   and say why in the commit.
