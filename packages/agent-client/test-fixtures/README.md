# Test fixtures

`wire-contract.json` is written by the Rust test `view::tests::the_client_wire_contract_matches_the_rust_types`
and holds the capability, every status and row kind, and one update using every field.

`scenarios/*.json` are language-independent transcripts of a client against a scripted server. A
runner plays the `steps` in order:

| Step | Meaning |
|---|---|
| `start` + `call` (+ `session`, `args`) | begin a client operation without waiting for it: `describe`, `instance`, `createSession`, `attach`, `raw`, `unsupported`, `answerTrust`, `send`, `resend`, `messageStatus`, `decide`, `answer`, `cancel`, `close`; `answerTrust` and `decide` take `devices` |
| `expectRequest` + `method`, `params` | the next request the client wrote must match exactly; its id is bound to the name. A `messageId` of `"$fresh"` matches a message id the bridge takes that no earlier request of the scenario carried |
| `expectNoRequest` | the client has written nothing since |
| `send` | server lines to deliver; `"$name"` stands for a bound request id; a string is delivered as a raw line |
| `await` (+ `result`, `error`, `bindSession`) | the operation's result matches, or it failed with the named error class and code; an error's `messageIdOf` names a bound request whose `messageId` the error must carry |
| `expectView` + fields | the session's current view matches the listed fields (arrays by length and element) |
| `expectWorkspaces` | the configured workspaces, by id and name |
| `expectStartupTrust` + `value` | the trust question payload the client holds |
| `expectDevices` + `value` | the names of the paired devices watching the session, as the client holds them |
| `closeTransport` | the connection ends |

Server lines are delivered in chunks the scenario does not control; a runner plays each scenario
under several chunkings and expects the same result.

The scenarios whose names start with `host-` are a client of the local host: joining a session another client left, recovering a missed update from a snapshot, and looking a send up and resending it. The TypeScript client plays every scenario in `tests/scenarios.test.ts`, and the Rust client in `crates/session-client` plays them in its `scenarios` tests.
