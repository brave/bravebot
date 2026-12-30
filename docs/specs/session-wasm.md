---
id: WASM
title: The session client's binding for WebAssembly
status: normative
governs:
  - crates/session-wasm/Cargo.toml
  - crates/session-wasm/src/lib.rs
  - crates/session-wasm/src/functions.rs
  - crates/session-wasm/src/session.rs
  - crates/session-wasm/smoke/smoke.mjs
  - session-wasm-bindgen/Cargo.toml
  - session-wasm-bindgen/src/main.rs
  - contrib/check-session-wasm.py
documented-by: none (internal: the binding has no behaviour of its own that a person sees; the desktop's host-client window and the host test client are what a person runs)
---

## Scope

`bravebot-session-wasm` is the Rust session client of [session-client.md](session-client.md) as the desktop and the host test client call it from JavaScript: the client's objects as JavaScript objects, built for `wasm32-unknown-unknown` with `wasm-bindgen`. The generator under `session-wasm-bindgen/` turns the built `.wasm` into the JavaScript module that loads it and its type declarations.

JavaScript owns the connection and the clock, as the platform does for the phone: it writes the lines the client asks it to write, passes the bytes it reads to the client, and runs the timers the client asks for.

Not here: the TypeScript adapter that gives these objects the interface of [session-view.md](session-view.md)'s client, which that spec covers; the phone's bindings, which [session-bindings.md](session-bindings.md) covers; and the client's rules, which [session-client.md](session-client.md) covers and this crate adds none to.

## Clauses

<a id="WASM-1"></a>
### WASM-1: the binding adds no rule of the client's and reads no row

Each call passes straight to the client's own call, and what the client answers crosses as JSON text: a result as the JSON of the client's value, a view as the JSON of the view the client holds, whole, and a payload in it as the JSON the bridge sent. A change to the view reaches a listener with no argument, and the listener reads the view when it asks. What the client refuses, retries, orders and keeps is the client's, and the binding branches on none of a row's content.

**Why.** A rule written here would be a second copy of one the phone has already, and two copies of a rule can disagree ([SHARE-001](../best-practices/shared-implementation.md#SHARE-001)). A binding that read a row would make a decision by content ([LAYER-2](layering.md#LAYER-2)).

`verified-by: by-construction (crates/session-wasm/smoke/smoke.mjs, which make check-session-wasm runs against the built module, describes a host, starts a session, sends, reads the view on demand and shows a listener is told with no argument; and crates/session-wasm/src/session.rs has no match on a row)`

<a id="WASM-2"></a>
### WASM-2: a function JavaScript hands over is kept by number, and the crate has no `unsafe` code

The client wants a transport and a timer that are `Send + Sync`, and a JavaScript function is neither. Each function is kept in a table of the thread under a number, and the client holds the number. A function is let go of when its listener is unsubscribed and when `release` is called for the client, which the caller does once the connection has ended and never from inside a callback of the client. A `write` that throws gives the client an error to handle. A `close`, a `cancel`, a listener or a hook that throws is not a failure of the client, and the client has no way to be told of it. A `schedule` that throws starts no timer, so the request it was for fails as one past its deadline does, a turn later.

**Why.** `unsafe impl Send` and `Sync` for a JavaScript handle would put an `unsafe` site in a crate whose root forbids it ([LAYER-4](layering.md#LAYER-4)), and would claim a thread safety that the single JavaScript thread only happens to have.

`verified-by: by-construction (the crate root forbids unsafe code, which cargo clippy for the WebAssembly target enforces in make check-session-wasm, and crates/session-wasm/smoke/smoke.mjs shows a listener not told after it was let go of and a client still usable after a hook and a listener threw)`

<a id="WASM-3"></a>
### WASM-3: a deadline is a timer JavaScript runs by number, and none is left once its request ends

The client's timer asks JavaScript for a timer with `schedule(milliseconds, number)` and for it to be stopped with `cancel(number)`, and JavaScript calls `fire(number)` when one is due. A deadline the client takes back, because its request was answered, failed, or ended with the connection, is stopped, and one that was never started is not kept. A `schedule` that throws starts no timer, so the request it was for fails as one past its deadline does, a turn later, and does not wait with nothing to end it. `waitingDeadlines` counts the deadlines the client has asked for and neither fired nor cancelled, and it is nought for a client whose requests have all ended.

**Why.** A timer kept for a deadline that was taken back holds its memory for as long as the deadline's period, and a request that is answered in time is the usual one.

`verified-by: bravebot_session_client::tests::a_deadline_is_run_or_taken_back_when_its_request_ends_however_it_ends`
`verified-by: by-construction (crates/session-wasm/smoke/smoke.mjs counts the waiting deadlines and the timers JavaScript holds after answered requests, and after a request past its deadline ended the connection, and a host whose schedule throws, whose request fails and leaves no deadline waiting)`

<a id="WASM-4"></a>
### WASM-4: a failure is an `Error` named for its kind, with the bridge's own message

A failed call rejects with an `Error` whose name is the client's name for the failure (`RpcError`, `JoinRefusedError`, `ConnectionLostError`, `UnknownSendError`, `CapabilityError`, `ProtocolError`, `UnsupportedError`, `StaleActionError` or `StorageError`) and whose message is the bridge's own message, without the client's wording around it. It has the properties the failure has: `code`, `outcome` (`rejected` or `unknown`), `reason` (the host's word, `past_ceiling` or `one_turn_grant`) and `messageId` for a send that may have reached the host. A refused join is a `JoinRefusedError` with code `not_allowed` and outcome `rejected`.

**Why.** The desktop shows the bridge's message and reads the code, so a message with the client's own text added would change what the person sees, and a reason read from a message could change when the host rewrites it ([HOST-15](local-host.md#HOST-15)).

`verified-by: by-construction (crates/session-wasm/smoke/smoke.mjs shows a refusal, a refused join, a send of unknown outcome and a send past its deadline each with its name, message and properties)`

<a id="WASM-5"></a>
### WASM-5: an argument that is not what a call takes fails the call and reaches no client

A request number that is not a whole number below 2^53, a list of device names or of answers that is not a list, a workspace list that is not a list of id, name and directory, and a decision word the client does not know each reject as an `UnsupportedError` before the client is asked, and nothing is sent.

**Why.** JavaScript has no types to refuse a wrong argument, and a number that was rounded to reach a request could answer the wrong question.

`verified-by: by-construction (crates/session-wasm/smoke/smoke.mjs shows a negative, a fractional, an oversized and a non-finite request number, given to decide, answer and cancel and refused by the binding itself, a list of names or of answers that is not a list, and a workspace list that is not a list of id, name and directory each rejecting as UnsupportedError, and that nothing was sent for the refused arguments of a session)`

<a id="WASM-6"></a>
### WASM-6: the module is loaded from a compiled module the caller gives, by the generator of the release the lockfile holds

`make session-wasm` builds the crate with the root release profile and no profile of its own, and the generator under `session-wasm-bindgen/` writes the module for a loader that is given a compiled `WebAssembly.Module` (`--target web`), so the module reads no file and uses no Node global, and the caller reads the `.wasm` from where it keeps it. The generator removes the function names and the producers section from the `.wasm`, so the output does not depend on the machine that built it. The generator is the release of `wasm-bindgen` the root lockfile holds, which `contrib/check-session-wasm.py` decides from both lockfiles and the generator's manifest.

**Why.** A `.wasm` built against one release's schema is refused by another's generator. A module that read its file would work in one place the desktop loads it from and not in the others: the package, the bundled main process and a test that bundles it.

`verified-by: by-construction (contrib/check-session-wasm.py compares the lockfiles and the manifest, with a selftest of each case, and crates/session-wasm/smoke/smoke.mjs loads the generator's output with an injected module and no file read by the module)`

<a id="WASM-7"></a>
### WASM-7: the crate is built for one target and reaches no link crate

The crate is empty on every target but `wasm32-unknown-unknown`, so no other build compiles its dependencies. It takes the client without its `link` feature ([CLIENT-21](session-client.md#CLIENT-21)), and its dependency graph for the WebAssembly target holds none of `bravebot-listener`, `bravebot-core`, `ring`, `rustls`, `cc` or `getrandom` 0.2. A build of it together with another package that wants `link` turns the feature on, so a check names this package alone.

**Why.** The desktop's client has no use for the phone's pairing, and a C build of `ring` could not be made for the target.

`verified-by: by-construction (contrib/check-wasm-graph.py reads the graph for this package alone, and make check-session-wasm runs it and builds and lints the crate for the target)`

## Known costs

- **The module is built by the release's container for each platform it ships on.** The `.wasm` is the same on all of them, and each cross-build image builds it and the copies of the architectures one platform's bundle packages are compared, so the cost is one more build of about ten seconds in each, not a platform's toolchain.
- **A trap leaves the object unusable.** The release profile aborts on a panic, and on this target an abort traps the module, after which every later call on the object that was running traps again and its promises never settle. The adapter that calls these objects marks a client dead on the first trap it sees, tells its listeners once, rejects the requests it is tracking and never calls the object again, and a view it had not read since its last change ends at the last view it read ([session-view.md](session-view.md)). It sees a trap that a call, `receive`, `transportClosed` or a deadline makes. A request's work runs later in the queue of `wasm-bindgen-futures`, and a trap there is not thrown to the adapter: it is an uncaught error of the process, and the module's state is left locked. The request's caller waits until the adapter next calls into the module, such as for a line received, a deadline or the transport closing, and that call traps and marks the client dead.
