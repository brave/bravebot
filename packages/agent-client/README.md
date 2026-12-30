# @brave/agent-client

A thin typed client for the bravebot session view. It drives a local `bravebot-rpc` process over
stdio, requires the `sessionView` capability (version 1), and applies the view updates Rust sends.
Rust owns session transitions and approvals, and the Rust session client of `crates/session-client`
frames, correlates and applies the view. This package calls it through its WebAssembly build and adds
the connection, the clock, this package's errors, and callbacks that cannot break the client. See
[the client contract](../../docs/design/mobile/client-contract.md#implemented-typescript-client)
and [the spec](../../docs/specs/session-view.md).

```
src/common   wire types, the AgentClient interface and the adapter over the Rust client
             (no Node, DOM, Electron or JNI)
src/node     the child-process adapter, which also loads the WebAssembly module
session-core the WebAssembly session client and its loader, copied from `dist/session-wasm` (not committed)
scripts      local-client: drives one session from a terminal
test-fixtures  wire-contract.json (written by a Rust test) and scenarios/ (language-independent)
tests        node:test suites, including ones that run a real bravebot-rpc
```

## Build

The package calls the Rust client through `session-core/`, which `pnpm run session-core` copies from
`dist/session-wasm` under the repository root, or from `SESSION_WASM_OUT`. Build that first with
`make session-wasm`. `@brave/agent-client/node` loads the module itself. Code that imports
`@brave/agent-client` alone, such as the desktop's main process, passes it the compiled module once,
before it makes a client:

```ts
import { useSessionCore } from '@brave/agent-client'

useSessionCore(new WebAssembly.Module(bytesOfBravebotSessionWasmBg))
```

## Use

```ts
import { connectStdio } from '@brave/agent-client/node'

const connection = connectStdio({
  command: '/path/to/bravebot-rpc',
  env: { HOME: process.env.HOME ?? '', PATH: process.env.PATH ?? '' }, // the child's whole environment
  workspaces: [{ id: 'project', name: 'Project', directory: '/path/to/project' }],
})
const session = await connection.client.createSession({ workspace: 'project' })
session.subscribe((view) => console.log(view.sequence, view.status))
await session.answerTrust(false) // always an explicit call
await session.send('hello')
```

A question the turn asks appears in `view.pending`. Answer it with `session.decide(request, 'approve' | 'reject')`
for a write, command or fetch, or `session.answer(request, answers)` for a user question. A reply for a
request that is no longer on screen is refused before anything is sent. `session.cancel()` refuses the
question and ends the turn.

`session.devices` holds the paired devices watching the session, and listeners are called when it
changes. Where `view.pending.asksAboutDevices`, or the startup question's `asksAboutDevices`, is
true, a yes may name any of them as the last argument of `decide` or `answerTrust` to let them go on
seeing the session it widens. By default it names none, and each is stopped.

A view that has `ended` is the last state received. It is not recovered. Against `bravebot-host`, a
new client can join the session: `instance()` lists the sessions the host holds, and `attach(id)`
joins one, whether or not another client is attached to it, and starts its view from the host's
snapshot. `bravebot-rpc` alone refuses both, so there start a new session.

A send whose answer was lost fails with `UnknownSendError`, which carries its `messageId`. Nothing is resent for you. After reconnecting, compare `instance()` with the instance the send went to, attach, and call `session.messageStatus(messageId)`. It answers `accepted`, `refused` or `not_received`. A `refused` answer with the code `internal` means the turn may have partly run. Only after `not_received` may `session.resend(messageId, text)` send it again, once, with the same text. A changed instance or a failed lookup leaves the outcome unknown.

## Listing and opening sessions

`listSessions()` and `openSession(id)` are part of `AgentClient` for a target that keeps sessions a person can come back to. `describe()` reports whether a target has them as `sessionList`. `RpcAgentClient` does not: it reports `sessionList: false` and rejects both with `UnsupportedError`, sending nothing.

## Try it from a terminal

```sh
npm run build
node dist/scripts/local-client.js --rpc /path/to/bravebot-rpc --directory /path/to/project \
  --trust no --decide prompt "your prompt"
```

`--trust yes|no` is required: the program never assumes a trust answer. `--decide` is `approve`,
`reject` or `prompt` (ask on the terminal; without a terminal, or after Ctrl-D, the answer is reject). A user question is
declined. The child inherits this process's environment, so it reaches the model the way `bravebot-rpc`
normally does. Released payloads are printed as one line of JSON with control and bidirectional
characters escaped; this is a diagnostic dump, not a display surface.

Before you use it:

- `--decide approve` approves every question the turn asks, including commands and fetches and writes of
  content that came from outside. Use it only on a project and a task you would approve anyway.
- The dump prints full prompts, approval details (including the text of files about to be written) and
  fetched pages. Keep the output out of CI logs and anywhere else shared.
- The bridge child inherits this process's whole environment, secrets included. Run the program from a
  shell that holds only what `bravebot-rpc` needs.
- If an answer cannot be sent, the program cancels the turn, and if the bridge does not end it within
  `--grace` seconds (default 10) it gives up and exits non-zero.

## The host test client

`dist/scripts/host-client.js` is a client for `bravebot-host` that a person or a test types into. The host starts it as one of its clients (`--client NAME --answers KINDS --program PATH`), and its standard input and output are the host's channel, so it reads its commands from `--input` (the terminal by default) and writes what it sees to standard error, each line starting with `host-client NAME:`.

```sh
bravebot-host --sessions-root <root> --workspace <dir> \
  --client desk --answers confirm,run,fetch,ask,trust --program "$(command -v node)" \
  --arg dist/scripts/host-client.js --arg --name --arg desk --arg --workspace --arg <dir>
```

Commands, one per line: `list`, `new`, `attach ID`, `send TEXT`, `cancel`, `trust yes|no`, `decide N approve|reject`, `close` and `quit`. The startup trust question is shown as a typed yes or no only when the host let the client answer trust, and the next line `yes` or `no` answers it. A question a turn asks is answered with `approve` or `reject` where the client may answer its kind, and is marked `answer on another device` where it may not. Every view line names the client that acted last. Use it with synthetic data, as with the relay.

## Check

`make check-agent-client` from the repository root builds `bravebot-rpc` and `bravebot-host`,
installs, type-checks (the common code with no ambient types), builds and runs the tests. Inside the
package, `pnpm run check` does the same once both are built; set `BRAVEBOT_RPC` or `BRAVEBOT_HOST` to
use a binary other than the one in `target/debug`. The tests use an empty home, a scratch project and a model
service of their own, and read no credentials or settings.

If the Rust view types change, regenerate the contract file with
`WRITE_WIRE_CONTRACT=1 cargo test -p bravebot-ui-bridge --lib the_client_wire_contract`, then update
`src/common/wire.ts`.

## Notes for embedders

- `env` is the child's whole environment. Pass only what `bravebot-rpc` needs, not `process.env`.
- Row and question `data` is released content that can come from untrusted sources. Show it as plain
  text with its label, and never as markup. The client does not read it or enforce this.
- `stderr()` keeps the last 64 KB the bridge wrote, which can include paths. Treat it as sensitive in logs.
- The bridge is the authority on what a session may do; the client only keeps callers to configured workspaces.
