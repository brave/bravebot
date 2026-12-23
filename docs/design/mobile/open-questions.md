# Mobile prototype open questions

Status: proposal. This file lists only what is unanswered or waiting for evidence. A decision goes in the [decision record](decisions-and-tradeoffs.md), behavior in the [specs](../../specs/README.md), and planned work in the [implementation plan](implementation-plan.md). **Unresolved** means an answer is still needed. **Awaiting validation** means the plan has a proposed answer that needs evidence. Neither status establishes implemented behavior. Each entry names the capability that needs its answer; unrelated work can proceed.

### Q1. Do the native screens meet the mobile interaction requirements?

- **Status:** native screens over a Rust core settled; device validation partly recorded for Android, on an emulator.
- **Question and reason:** do the implemented screens meet the required responsiveness, input, accessibility, approval-display, and lifecycle behavior on the tested platform?
- **Current assumption:** Compose on Android and UIKit on iPhone and iPad, over one Rust core, for both modes, as recorded in the [UI decision](decisions-and-tradeoffs.md#1-native-screens-on-each-platform-over-a-shared-rust-core). No competing framework proof is required.
- **Evidence needed:** device checks of a transcript, composer, and complete approval card, covering responsiveness, keyboard, scrolling, accessibility, labels, and lifecycle. Record gaps and untested platforms.
- **Android emulator result (2026-12-17):** the debug build's transcript, composer and write approval card on one emulator (Android 17, API 37, `sdk_gphone16k_arm64`, 1080 by 2424 at 420 dpi), not a phone.
  - Responsiveness: three cold starts took 577, 595 and 584 ms (`am start -W`), and the card was on screen 2 s after launch. Frame timing was not measured.
  - Keyboard: with the keyboard open the composer and the card, with both of its buttons, stay above it, and the transcript stays on screen above the card.
  - Scrolling: at a text scale of 2.0 the card scrolls inside its own area, its yes is shut with the hint until it is scrolled to the end, and opens after the swipe. The accessibility tree reports the shut yes as disabled.
  - Text size: at 2.0 the screens stay usable, the composer's placeholder wraps, and the last changed line is cut at the card's edge until it is scrolled.
  - Night mode: the dark roles draw the rows and the card.
  - Rotation and text size changes keep the session, since the activity handles them without being recreated.
  - Gap, rotation: in landscape the card and composer take most of the window, and the transcript shows about one line. The app locks a phone (a display whose smaller side is under 600 dp) to portrait, so a phone in a full window does not reach this; Android ignores the request in split-screen, where a phone can still show this layout. A tablet or a desktop window still rotates, and this layout of the card there is not checked.
  - Gap, reading: the presenter counts a card as read once it was at the end, so a card that fit at a text scale of 1.0 and then scrolls at 2.0 keeps its yes open with no hint. The person had read all of it at 1.0.
  - Gap, lifecycle: after Home and a return the recorded session's link is not restored. The card is gone, the composer says the connection was lost and to start a new session, and nothing in this build starts one. A host's reconnect is [item 5](implementation-plan.md#5-pair-the-android-app-with-a-real-host).
  - Label spoofing: the recording holds no direction control or other character a mark stands for, so no mark was drawn on the device. `ContentIsSetApartTest`, with the other unit tests of the models, checks that every kind of row and every kind of card draw content apart and keep its marks.
  - Cards for a command, a fetch and the agent's questions (an emulator, Pixel 7, API 37, 1080 by 2400): the recorded session was answered end to end. A command's yes stayed shut with the hint until its card was scrolled to the end and then opened; a fetch's opened at once, since its card fits; the Send of the question stayed shut until a choice was taken; and the session ended with the reply. The keyboard, text size, rotation and night mode were not repeated for these cards.
  - Rests on this run only: the composable's wiring of the new cards, meaning a tap on a choice reaching `choose`, typing reaching `typeAnswer` with the first value not sent, the typed text clearing when a choice is taken, and the buttons reaching `sendAnswers`, `decline` and `trust`. The functions they call, and which answer each control sends, are unit-tested.
  - Not tested: the trust card (the recording has none), TalkBack, a physical phone (the S22), process death, split-screen and a change of language.
  - Contract: no change is needed. The landscape gap is a layout limit of the card, and the reading gap follows the presenter's rule that a card read to its end stays read.
  - Recovery: the lifecycle gap is one this build cannot recover from, and the debug app has to be stopped and started. Item 5's reconnect is what closes it.
- **Before:** expanding the screens beyond the first device proof on each platform (the iPhone app's first screens, and the Android app's on a phone with TalkBack).

### Q3. How are embedded API keys set up, stored, and revoked after device loss?

- **Status:** awaiting validation.
- **Question and reason:** where do embedded-mode API keys come from, how are they entered and stored on the phone, and how can they be revoked if the phone is lost? Secure entry, request use, and teardown must keep API keys out of the UI's managed state and preserve Rust credential-buffer protections, including for the copy a UniFFI call makes.
- **Current assumption:** test native secure entry, the proposed storage and authentication settings, and stopping embedded work on lock/background with one separately issued, revocable gateway API key entered by the person on the phone and bound to a confirmed endpoint. These mechanisms are provisional; revise them when device evidence supports an alternative that preserves the [credential requirements](architecture.md#embedded-model-credentials) and foreground-only scope. Model and pairing credentials remain separate.
- **Evidence needed:** demonstrate API-key issuance/setup, secure entry and storage, and the architecture's lifecycle checks with test keys: lock, invalidation, backup/restore, deletion, endpoint changes, and log exclusion. Verify provider-side API-key revocation without access to the lost phone, separately from host-pairing revocation. Local deletion does not establish provider-side revocation. Record any platform requirement that cannot be met.
- **Before:** real-backend embedded use. The proof of running the agent on the phone can use a controlled model stub without production credentials.

### Q4. Which iOS capabilities and distribution routes can be supported?

- **Status:** awaiting validation of embedded capabilities; distribution eligibility unresolved.
- **Question and reason:** which on-device tools work within iOS limits, and which distribution route permits the intended on-device agent and remote-control features? Host tool execution is governed by host permissions and authorization, not the phone's sandbox.
- **Current assumption:** begin the on-device agent proof with developer-installed, foreground execution and app-private files. This proof excludes shell commands, downloaded executables, package installation, and arbitrary filesystem access. Those exclusions do not apply to remote host tools. Assess app distribution separately for the features shipped in each mode.
- **Evidence needed:** hardware results for the supported tools and lifecycle, with device/OS and distribution method recorded; review the enabled features, entitlements, SDKs, privacy disclosures, and account flow against current platform rules. Follow the [iOS limits](architecture.md#ios-capability-and-distribution-limits); record uncertainty rather than predict store acceptance.
- **Before:** advertising an embedded capability, and before TestFlight/App Store submission or promising that distribution route. Other platform and local host work can proceed.

### Q5. What dependency cost does the mobile app add?

- **Status:** dependency selection unresolved; the review and check requirements are settled.
- **Question and reason:** which runtime, native, and build dependencies are necessary, and can their cost be justified under the repository's existing policy?
- **Current assumption:** UniFFI and the Rust targets for Android and iOS, the platforms' own UI and TLS libraries, and no extra UI kits or state frameworks.
- **Evidence needed:** direct/transitive dependency inventory, licences, scripts and native-code review, reproducible builds, and advisory/check coverage for the selected managers under the [dependency plan](decisions-and-tradeoffs.md#9-mobile-dependencies-and-builds).
- **Before:** landing the additions: UniFFI's generator with its review, then its runtime with the phone's Rust client, and Gradle and Swift Package Manager with the first app that uses them; reassess the cost once the Android app's first screens are checked on a device.

### Q10. How does a person learn that a question is waiting when the app is not on screen?

- **Status:** awaiting validation.
- **Question and reason:** the phone holds a connection only in the foreground (decision 21) and the app sends no notifications ([app-shell.md](app-shell.md) leaves them out). A phone in a pocket hears of no question, and where no other attached client can answer, the host refuses the question when it is asked, so the turn goes on without the refused effect (decision 8). Away from the host every such question is refused.
- **Current assumption:** two parts together.
  - **The host waits.** A question that only a paired device could answer is held for a bounded time instead of refused at once, so a person who opens the app answers it; past the bound it is refused as decision 8 says. This changes decision 8, and the turn waits meanwhile.
  - **A Brave push relay sends a push with no content.** The APNs key and the FCM credential belong to the app's publisher, so they cannot sit on each person's host, where anyone could take them from their own and push to every install. A small relay that Brave runs holds them. When the host starts to wait, it sends the relay only the push token of each `control` device whose grant covers the session and that something waits, and the relay sends the push. No label, prompt, path or other session content reaches the relay, Apple or Google, and the lock screen shows only that something waits. The relay learns that a host with some token is waiting and when, which is the privacy cost. The phone hands the host its push token when it pairs, and the token goes with the pairing (decision 13). The host authenticates to the relay with a credential of its own that the relay can rate-limit and revoke, held under the [credential protection spec](../../specs/credential-protection.md), and the [network egress spec](../../specs/network-egress.md) gains a clause for the requests to the relay. The relay is a Brave service and needs its own operations and privacy review before it exists. Holding the connection in the background is not used: iOS suspends a backgrounded app, and Android's foreground service costs battery and would let the host treat a phone in a pocket as able to answer.
- **Evidence needed:** the bound on the wait and what a waiting turn shows the other clients; that a push reveals nothing beyond its arrival and its time, on each platform's lock screen and in what the relay, Apple and Google receive; how the relay authenticates and limits hosts, and how a host's relay credential is issued, held and revoked; a push delivered with the app suspended and with it closed on each platform; and tests that a waiting question is answered once, refused at the bound, and not shown to a device whose grant does not cover the session.
- **Before:** the demonstration of use away from the desk. It can be built once decision 22's host change has landed.

## Keeping this record current

Update an entry when its assumption, evidence, or required checkpoint changes. When an entry is answered, record the decision in the decision record, the requirement in the architecture or contract, the work in the plan and the behavior in a spec with the change that makes it true, then delete the entry. Identifiers are not reused, so a gap in the numbering is a deleted entry.

Add a question when it affects a capability, security boundary, or delivery choice. Routine names, numerical limits, and libraries can be chosen during implementation and recorded with their tests. Keep stopping points and scope cuts in the [implementation plan](implementation-plan.md#stopping-points-and-scope-cuts); review remaining work there as these questions are answered.
