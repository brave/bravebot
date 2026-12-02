# Mobile agent and remote-control prototypes

Status: the Rust session view, the stdio TypeScript client in `packages/agent-client`, exact action targets, the local host `bravebot-host`, which serves several named clients at once and attaches several of them to one session, bounded snapshots and send recovery, the desktop as one of the host's clients ([desktop prototype mode](desktop-prototype.md)), and authenticated networking are built: a paired phone is served the host's real sessions held to the ceiling set at pairing, and a yes on the host that widens a session asks whether each phone watching it may keep watching. No phone app is built: the React Native prototype and its development relay are removed. The phone apps are to be native, Kotlin with Compose and Swift with UIKit, over a Rust client core ([decision 1](decisions-and-tradeoffs.md#1-native-screens-on-each-platform-over-a-shared-rust-core)); of that core only the crate that holds the view's wire types is built. The [remaining work](implementation-plan.md#remaining-work-in-order) is one ordered list. See [current local scope](client-contract.md#implemented-typescript-client).

Start with the [executive summary](executive-summary.md). It is written to stand alone for readers who need the goal, design choices, implementation sequence, and prototype limits.

## Problem and intended result

Bravebot mobile should support both an agent executing on the device and remote control of sessions executing on a user's host machine. Coding is an initial proving task; the mobile product should also support other useful work as its tools and permissions expand.

Write the screens natively, in Kotlin with Jetpack Compose on Android and Swift with UIKit on iPhone and iPad, over one Rust core that holds the client and the state each screen draws. Validate the first session and approval screens on devices before expanding the UI. Keep shareable session behavior and presentation transforms in Rust; the platform code supplies layout, input, the TLS connection, keys and lifecycle. See the [UI and Rust decisions](decisions-and-tradeoffs.md#1-native-screens-on-each-platform-over-a-shared-rust-core). Android is built first, because an agent can already drive and check an Android app with Androperator; the iPhone and iPad app follows on the same core, as the [remaining work](implementation-plan.md#remaining-work-in-order) orders it; record platform coverage. Give it one session client interface with embedded and remote adapters. The user explicitly chooses an execution target such as “This device” or a paired host. A session has one execution owner, with its own files, tools, credentials, permissions, and records. Switching targets selects or creates a session; it does not migrate live execution or copy grants.

On-device agent execution means the Rust agent runs on the phone. Model inference is a separate configuration choice: the agent may still use a remote model service. On-device execution does not promise an on-device model or offline operation.

For remote sessions, users can leave the desktop, read progress on the phone, send a follow-up, answer a permission request, or stop work. The host retains execution and state while the phone connection may disappear. Beyond the prototype, one host serves the same sessions to the desktop app and to Android, iOS and iPad apps at once; a session started in the terminal UI is not reachable from them ([sessions the terminal UI runs](implementation-plan.md#sessions-the-terminal-ui-runs)). See the [end goal](implementation-plan.md#end-goal-beyond-the-prototype).

The first deliverable, a TypeScript client interface and client on the local host machine driving a real RPC process, is implemented in `packages/agent-client`. Run a bounded embedded proof, with the agent linked into the same Rust core the native screens call, as a parallel track; it does not gate host development. The UniFFI bindings serve both platforms; the Rust/JNI work on `android-shell` shows which agent crates build for Android. The persistent host is built; connect the native screens to it through the remote adapter. Remote control is the first substantial end-to-end prototype; the early embedded exercise tests the shared interface and native integration without requiring full on-device capability.

## Delivery rule

The first work defined the thin client interface and the shared Rust view, exposed that view as an additive RPC capability, and proved the client against the real process. The plan sets security boundaries and milestone evidence; it is not intended to settle every implementation detail in advance.

This is intentionally a high-level plan, not an exhaustive specification of every edge case or behavior. Implementation will reveal gaps, platform limits, and better choices. Some discoveries will require implementation and behavior changes not described here. Resolve them as they arise and update the affected design, specs, and tests. The acceptance checks are a starting set; extend them for risks found during implementation.

Resolve a gap before enabling the behavior it could make unsafe. Prefer a narrow supported behavior and a clear refusal or unknown outcome over a larger recovery system. Choose routine names, limits, timeouts, and libraries during implementation, record them in the contract, and test the chosen boundary. Revise design decisions when implementation evidence warrants it; completing the plan in advance is not a condition for starting work.

The first planned on-device agent proof uses one session and demonstrates a turn with one supported question or approval. The first secure remote checkpoint uses fresh host-owned sessions shared by the phone and a local test client. The full demonstration adds the embedded proof and use away from the desk, with the desktop as a client of the host, which is built; see the [delivery checkpoints](implementation-plan.md#first-secure-remote-checkpoint). Existing saved-record import, full desktop parity, automatic restart, crash-safe queues, and complete retained history may follow independently. In the remote prototype every attached local client and every paired device with a `control` grant can send, answer and cancel with no takeover step, and it uses an isolated session store and no shared follow-up queue. Scope reductions must be visible in the UI and capability contract. Authentication, correct approval targets, content labels, one running turn per session, and approvals answered once are not optional.

## Documents

- [Decisions and tradeoffs](decisions-and-tradeoffs.md): deliberate scope choices, costs, and revisit criteria.
- [Open questions](open-questions.md): questions still unanswered, choices awaiting validation, and the evidence needed before enabling each capability.
- [Executive summary](executive-summary.md): standalone human-readable plan, implementation steps, security boundaries, and completion criteria.
- [Client interface and local validation](client-contract.md): operations, transport responsibilities, capabilities, and shared contract tests.
- [Architecture and security](architecture.md): session ownership, protocol changes, reconnect behavior, permission boundaries, and tradeoffs.
- [Implementation plan](implementation-plan.md): scope, what is built, the remaining work in order, checkpoints, reduced deliverables, and completion criteria.
- [Reaching the host from a phone](reaching-the-host.md): what stops a phone from connecting (firewalls, local network permissions, routes), the host's readiness check, and the walkthrough screens.

These documents are the authoritative mobile design proposal. They describe planned work, not implemented guarantees, and do not replace Bravebot's [normative specs](../../specs/README.md). The findings below come from source review; they are not runtime validation.

## Current mobile status

The TypeScript client, the shared Rust view and the local host are built on `main`. No phone app is built. Running the agent on the phone is not started.

The [android-shell](https://github.com/brave/bravebot/tree/android-shell) branch is an unmerged Android proof of concept, six commits by Aubrey Keus and far behind `main`. Two parts of it are relevant, both to running the agent on the phone: the Rust/JNI binding, which runs the agent and UI bridge inside the Android app, and the input restrictions of its Kotlin host (`Host.kt`), which allowlists bridge methods and strips `turn.send` fields as the desktop main process does, with Node tests (`ui/scripts/android-host.test.mjs`) that keep the two lists equal. Those tests read source and do not exercise JNI or Kotlin at runtime. Its WebView renderer and layout are superseded by the native screens. When that work starts, check whether the binding and restrictions still apply, take it by cherry-pick or merge where feasible to keep authorship, and otherwise credit the original author and commits in the adaptation.

## Desktop behavior that the desktop's host-client mode changes

- `ui/src/main/bridge.ts` runs `bravebot-rpc` as one child process for the app, and `ui/src/main/index.ts` disposes it when the window closes or the app quits. Desktop sessions end with the window.
- The renderer holds and dispatches follow-up messages (`ui/src/renderer/use-turn.ts`) and inserts submitted prompts into its own transcript. The bridge rejects a turn while another runs. Prototype sessions reject a busy send and keep the draft; ordinary desktop queues keep their behavior.
- Electron's main process allowlists bridge methods and strips raw file lists from renderer turn requests. The host enforces its own allowlist ([local-host.md](../../specs/local-host.md)); Electron's list is not reused for it.

## Recommendation

The TypeScript package at `packages/agent-client/` is the client the desktop's host-client window uses, from the Electron main process, and the host test client that a person or a test types into. Its tests run it against a real `bravebot-rpc` and `bravebot-host`, and they are the evidence for the session view's client rules ([RPCVIEW](../../specs/session-view.md)). Its `test-fixtures/` hold the language-neutral scenarios and the wire contract that a Rust test writes, so neither client's types drift from the Rust ones. It applies the view the Rust execution owner computes, with no second reducer, and its common module has no Node, DOM, Electron or JNI dependency.

The phone does not use it. Its client is the Rust core of [decision 21](decisions-and-tradeoffs.md#21-the-phones-core-reads-bytes-from-the-platforms-connection-and-sends-each-screen-its-changes), which runs the same scenarios. The [remaining work](implementation-plan.md#remaining-work-in-order) then moves the desktop and the host test client onto that Rust client through a Node binding, and the package becomes a thin adapter that translates its interface, so the client's rules have one implementation.

The host is one Rust process that owns the bridge library and serves local clients over anonymous socket pairs, with a network listener only under `--listen`. Running the agent on the phone links it into the same Rust core behind the same session interface, independently of the host work.

Let every attached device see the session, as far as its grant and the [display allowlist](decisions-and-tradeoffs.md#19-a-paired-device-is-an-approved-screen-that-receives-an-allowlist-of-events) allow. A local client or a paired device with a `control` grant can send, answer and cancel, with no takeover step between desktop and phone; the view shows which device acted last. Reject sends during an active turn rather than building a shared queue. Protect text sends with a message ID recorded before dispatch and explicit status lookup; do not build generic mutation retries. Keep unknown outcomes honest after host restart.

Before phone access, enforce authentication, host identity, the restricted operation/reply-field list, read/control scope within the grant's ceiling, and private-display destination authorization. An authenticated `control` phone answers every question the bridge asks a person, scope-expanding ones included, within a visit its owner's biometric opened ([decision 25](decisions-and-tradeoffs.md#25-an-authenticated-control-phone-answers-as-the-person)); after pairing, no question or choice in a session needs the computer. Demonstrate approvals with the phone foregrounded; locked/backgrounded-phone waiting and notifications come later, through the bounded wait and Brave push relay of [Q10](open-questions.md#q10-how-does-a-person-learn-that-a-question-is-waiting-when-the-app-is-not-on-screen).

A private network is sufficient for the remote demo. The host binds a tailnet address directly ([decision 15](decisions-and-tradeoffs.md#15-the-host-listens-on-one-chosen-address)). Tailscale Serve in HTTPS mode would, unverified, replace the host's certificate and break key pinning, and it is not an application authorization mechanism. See [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve).

The order of what is left is the plan's [remaining work](implementation-plan.md#remaining-work-in-order): the phone's Rust client and screen logic, the Android app, pairing it with the host, the keys and checks that let it answer as the person, the iPhone app, notifications and use away from the desk, with running the agent on the phone in parallel. Shared queues, saved import, automatic restart, and broader on-device tools are not prerequisites.

The proposal uses native screens over one Rust core for both remote control and embedded execution. Embedded real-backend use requires the [credential lifecycle](architecture.md#embedded-model-credentials); iOS capability and distribution claims require the [platform checks](architecture.md#ios-capability-and-distribution-limits). New packages follow the [dependency plan](decisions-and-tradeoffs.md#9-mobile-dependencies-and-builds). Source findings do not establish demonstrated behavior.

## Document ownership

Maintain this proposal in `docs/design/mobile/`. Earlier notebook drafts are historical copies. Update these documents as implementation resolves open choices, and add normative specs and test evidence with the behavior they govern.
