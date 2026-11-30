# Bravebot mobile: executive summary

## Two modes in one app

![One React Native app and shared session client support an on-device agent and remote control of an agent on the host machine.](mobile-modes.png)

- **On-device agent:** Bravebot runs on the phone, using its available tools, files, and permissions. It may still call a remote model service; offline inference is not promised.
- **Remote control:** the phone starts sessions, reads progress, sends follow-ups, answers supported permission requests, and cancels turns running on the user's host machine. The host owns execution and state when the phone disconnects.

Each session stays with its chosen execution target. Switching targets never moves live work or transfers permissions. Coding is an initial proving task; both modes should support other useful work.

## Why React Native

The prototype uses React Native for native mobile controls and shared Android/iOS screens. Validate responsiveness, approval legibility, accessibility, keyboard behavior, scrolling, and lifecycle handling in the first device proof before expanding the screens. See the [UI decision](decisions-and-tradeoffs.md#1-react-native-for-both-mobile-modes). Neither platform has delivery priority.

Keep shareable behavior in Rust. Both execution modes call the same Rust session-view and approval code; the thin TypeScript package in `packages/agent-client/` handles transport and UI wiring. Validate the new view capability through a real local RPC process, independently of the desktop app.

## Implementation order

```mermaid
flowchart TD
    S1["1–2a · Start here<br/>Define and test the local client<br/>Prove the interface and shared screen state"]
    S3["3a–3c · Host foundations<br/>Build the persistent host<br/>Exact targets, ownership, client loss"]
    S3d["3d · Phone experiment<br/>Try the phone early<br/>Synthetic data and controlled tools only"]
    S4["4a–4b + 5a · Local validation<br/>Add recovery and shared control<br/>Snapshots, send IDs, two clients on one session"]
    S6["6–7 · Network and phone<br/>Enable secure remote control<br/>Build the decided pairing and scope first"]
    S8["8 · Full prototype<br/>Demonstrate both modes<br/>Desktop and phone act on the same session"]
    S2b["2b · Parallel<br/>Prove on-device execution<br/>Build on android-shell"]
    S5b["5b · Parallel<br/>Integrate the desktop app<br/>Supported prototype sessions"]
    S1 --> S3 --> S3d --> S4 --> S6 --> S8
    S1 --> S2b --> S8
    S4 --> S5b --> S8
```

Security gates apply before real-session control or network exposure.

**Remote control is the first substantial end-to-end prototype.** Test the interface locally first, discover phone lifecycle problems early, then add recovery and secure networking. Embedded work proceeds in parallel; desktop integration does not block the initial phone work. Both remain part of completion.

Use **red → green → refactor** for each small behavior: show the intended test failure, implement it, then improve the code with tests passing. Follow `testing-preflight` and demonstrate that selected security and concurrency tests catch plausible faults.

The first deliverable is the local client proof. The [first secure remote checkpoint](implementation-plan.md#first-secure-remote-checkpoint) then uses a local test client for host setup and as a second client on the phone's session; embedded work and desktop attachment can follow. Both remain required for full completion. Use the [checkpoints and scope cuts](implementation-plan.md#checkpoints-and-scope-cuts) to choose the next deliverable based on demonstrated behavior and remaining work.

## Current mobile status

See the [README](README.md#current-mobile-status) for what is built and for the unmerged `android-shell` proof of concept.

## Known limits and open decisions

- **Small scope:** one user, one host, one prepared workspace, and fresh sessions. Every attached local client and every paired device with a `control` grant can send, answer and cancel with no takeover step, and a `read` device only watches, and the view shows which device acted last. Busy sends retain a draft; there is no shared queue.
- **Host sessions only:** a phone reaches only sessions the desktop app runs on the host. A session started in the terminal UI, background sessions included, cannot be followed or controlled from the phone or the desktop app while it runs. Making the terminal UI a host client is separate work; see [sessions the terminal UI runs](implementation-plan.md#sessions-the-terminal-ui-runs).
- **Foreground approvals:** unavailable questions are refused; startup trust stays unanswered until a client that may answer it does, which from stage 6 can be a `control` phone for one session. Command-output admission remains host-only. Reading test failures may therefore need the desktop to answer.
- **Bounded recovery:** reconnect uses a recent snapshot. Message IDs protect against duplicate sends while the host lives. Restart can leave outcomes unknown; do not automatically resend uncertain work. Closed means the worker stopped, not that saving succeeded.
- **[Security decisions](decisions-and-tradeoffs.md#13-device-keys-and-the-pairing-list-live-in-host-memory):** Local clients attach over anonymous socket pairs with no named local endpoint, validated against the host process on macOS and Linux ([stage 3b](implementation-plan.md#3b-add-the-direct-rust-local-host) lists the untested cases), and no client the host did not launch attaches ([HOST-13](../../specs/local-host.md#HOST-13)). The transport, pairing, revocation, the `read` and `control` grants, the heartbeat, the scope check and the private-display policy are built, and a paired device is served the host's real sessions ([decisions 13–20](decisions-and-tradeoffs.md#13-device-keys-and-the-pairing-list-live-in-host-memory)). Asking about paired devices when a widening is approved, and Tailscale reachability, are not built. Early phone experiments use synthetic data and controlled tools over the restricted development transport.
- **Embedded credentials and iOS:** begin with a model stub. Real backend use needs native protected credential storage and an external revocation route. iOS embedded tools are limited to compiled-in, foreground, app-private operations; store distribution and remote use need separate policy review. See the [architecture](architecture.md#embedded-model-credentials).
- **Dependencies:** keep the adapter package independent of a root npm workspace. Review the React Native and native dependency trees under the existing repository policy and extend checks to their new paths before use.
- **Security rules remain binding:** pairing does not approve agent actions. Preserve labels, private-content authorization, exact action targets, and the rule that untrusted content never enters the driver or planner context.

Defer full history, automatic restart, public relays, push notifications, and broad on-device tools. See [decisions and tradeoffs](decisions-and-tradeoffs.md) for reasons and revisit criteria.

## What counts as done

The same React Native app demonstrates a bounded on-device session and remote host control: start work, continue desktop-started work, answer supported approvals, and deny or cancel, with each device showing the other's actions. Record device evidence for permissions, labels, ownership, reconnects, and duplicate-send prevention.

Beyond the prototype, the goal is one host serving the same sessions to the desktop app and to Android, iOS and iPad apps at once. A session started in the terminal UI is not reachable from those apps until the terminal UI becomes a host client, which is separate work. See the [end goal and later work](implementation-plan.md#end-goal-beyond-the-prototype).

This is a high-level plan. Implementation will reveal gaps and new behavior; update the design, specs, and tests as those findings arise. Do not wait to predict every edge case, and resolve security gaps before enabling the affected feature.

Details: [client contract](client-contract.md), [architecture](architecture.md), and [normative specs](../../specs/README.md).
