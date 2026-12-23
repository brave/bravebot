# Mobile app shell

Status: the Android transcript, composer, sessions list, Calls made, the head and Close, and the wide-window layout are built; the iPhone app and the target indicator are not. This page is what the native apps of the [remaining work](implementation-plan.md#remaining-work-in-order) implement: Compose on Android, and UIKit on iPhone and iPad, over one Rust core. Where it and the plan differ, the plan governs. A connection whose answers are empty (a `read` grant) offers no send, cancel or answer, and pairing, the kept pairing and pending-send records, and the wide-window layout are in the plan's scope.

## Purpose

The shell is the phone app: a chat screen with a transcript, composer and approval card, a drawer that lists sessions, and a drawer that lists the calls a session made. Its screens draw a state the Rust core computes, and they never depend on which target is behind it, so a target is added without changing the screens.

## Behavior

### Opening and navigation

- The app opens on a new empty session in the selected target.
- A button in the top left corner opens the sessions drawer on the left. Android Back closes the drawer before it does anything else.
- The drawer shows, from top to bottom: the target indicator, a New session action, and the sessions for the selected target.
- New session offers the workspaces from `workspaces()`. The app calls a workspace a project, as the desktop does; the client interface keeps the name workspace.
- A session row shows a snippet of its first prompt on one line, then the project name and the session's state in words, and an Answer mark when a question is waiting. Tapping the row opens that session, and tapping the one already on screen only closes the drawer.
- A target that cannot list sessions says so in the drawer in place of the list. A failed list request is shown as a failure, not as an empty list, and keeps the last list with a note until a newer request succeeds. An empty list says "No sessions yet."
- Switching target selects another list. It never moves a live session.
- The target (for example a host or This device) is visible in the drawer, the session header and every approval card.
- The head sits on the ground above the conversation card. From left to right: the menu button, the session title, the target as an outlined pill, and a button that opens the Calls made drawer on the right.
- The Calls made drawer slides in from the right as a card on the ground, as the desktop's inspector does. It has one tab, Overview, and one section, Calls made, with a count, a fold control and one row per call of the session in order: a terminal glyph and `Verb(target)` in the monospace type, for example `Read(package.json)`. A running call carries a Running chip, a call on outside content carries a From outside chip, and a failed call is drawn in the error colour. An empty list says "No calls yet." Tapping outside the panel or Android Back closes it.

Opening a session means different things by target. Against a host it attaches to a live session, shows bounded history with omissions marked, and joins it; every attached client may act, with no takeover (decision 5). Opening a saved record is not offered, because saved-record import is excluded from the prototype.

### Transcript

- Rows render by kind: `prompt`, `narration`, `quarantined`, `approval`, `reply`, `error`, `activity`.
- Released content (`quarantined` rows and any row whose payload carries a label) renders as plain text. The label is always visible, in a region the content cannot draw into.
- All row text is plain text in the first pass, including replies. Whether replies render markdown is decided later.
- Control, format, separator and bidirectional characters are escaped so they are visible and cannot reorder surrounding text. Long lines wrap.
- When the view no longer keeps a session's earliest rows, a note above the first row kept says how many are not shown. A session with no rows kept shows that note and not the empty state.

### Approvals

- The pending question is a card pinned above the composer while it waits. The transcript holds a summary row for it: what is asked, about what, and whether it is waiting, approved, rejected or answered. The app remembers the person's own answer per row, because the view does not say how a question was answered.
- Every field the [client contract](client-contract.md#first-non-stdio-listener-allowlist) lists for the kind is shown: the full command, the program it resolves to and where it runs for `run`; the host the request connects to, apart from the address as sent, for `fetch`; the path, effect, changes, credentials found and notes for `confirm`; the questions and offered choices for `ask`. A write of untrusted text carries a dashed warning band in words.
- A card taller than its viewport scrolls and says "Scroll to read the rest before you approve" until the end is reached. Approve stays off until then, so a person cannot approve what is below the fold. Reject is always available.
- Only the pending request can be answered, and a reply carries the request number the card showed. A reply for a request that is no longer on screen is refused by the client and the app shows the refusal.
- A payload that does not read completely, or that names a request other than the pending one, is shown as unanswerable. The card has no buttons; it says to cancel the turn, and the composer's Cancel control is the only way to refuse the question. A question of an unsupported kind is handled the same way.
- A command is approved once and the reply never carries `remember`.
- Every word of a card that came from the agent or from outside is drawn through the escaping text, including the program names and paths of a command, the headings and the choices of a question, and the labels a screen reader speaks. A question takes either a choice or typed text for each prompt: typing clears the choice and choosing clears the text, so what is shown is what is sent.

### Composer and status

The composer is the desktop's two-tier object: a message box with a round send control at its lower right, and under it a strip naming the folder the session works in. A sentence above it says why sending is not possible, or what failed.

| Status | Composer |
|---|---|
| `awaiting_trust` | The box is disabled, and the trust card is pinned above it. |
| `idle`, `completed`, `failed`, `cancelled` | Send is available once there is text. |
| `running`, `waiting` | The round control becomes a stop control labelled Cancel. The field stays editable so the draft can be written, but it cannot be sent. There is no queue. The control stays at the end of the box. |
| `detached`, or a view that has `ended` | Disabled with the reason (closed, connection lost, sequence gap). No recovery is claimed. |

### Empty session

A session with no rows shows "Ready in" and the project name, one sentence on what to ask and that nothing is written without approval, and, once trusted, the suggested prompts: "Summarise this project" and "Find and fix a bug".

### Look

The app takes its look from the desktop. Colors, radii and type are Leo's resolved tokens for light and dark under the desktop's role names, so a role means the same thing on both. The window is the ground (`surface.app`), and the conversation is a card on it with a hairline border and the card radius, inset 8 from the screen edges. The conversation reads at the large role (16 on 24), text inside cards at the default role (14 on 22), activity and metadata in the small roles, and the empty state's heading at the page-title role. Accent is used for the primary action, selection and the active tab.

The app icon is the desktop's mascot, from `ui/build/icon.svg` and the Icon Composer document `ui/build/icon-composer/icon.icon`: an adaptive icon with a themed monochrome layer on Android, and the Icon Composer icon on iOS.

Differences from the desktop: cards carry no elevation shadow, decision cards have no kind icon in the head, the inspector has no Plan section or Files tab, and the composer shows no model, mode or branch controls, because the view carries none of them.

### Layout

On a narrow window the sessions list and Calls made are drawers. On a wide window, an iPad or an Android tablet, the sessions list, the conversation and Calls made sit side by side, as the desktop's window does. The Android app locks a phone to portrait, except in split-screen where Android ignores the request, and lets a tablet, an unfolded foldable and a desktop window rotate. A phone is a display whose smaller side is under 600 dp at the user's display size, read from the display and not from the window, which Android may letterbox or split; Android 16 and later ignore an orientation request on a display of 600 dp or more for an app that targets them, and the app asks for no request there. The composer sits against the keyboard while it is open. Accessibility checks (screen reader labels, text size) and keyboard and scrolling behavior are recorded as the device evidence Q1 requires.

## Words

Each state a screen draws is said with a message of the catalogs every front end reads, the `phone-` messages, in the language of the phone. The presenter names the message by its id and gives the values for its holes, and the bindings say it in Rust, in the language tag the app passes, so neither app holds a word of its own for a state or forms a plural itself ([BIND-9](../../specs/session-bindings.md#BIND-9), [LOCALE-9](../../specs/localization.md#LOCALE-9), [PRESENT-16](../../specs/session-presenter.md#PRESENT-16)). What an app is given is the words as pieces: the catalog's words with every number written in, and the content from the agent or from outside as the segments the presenter marked, in the place the message holds them, so its marks are drawn and the content is never part of a message's words. A composable or a view draws the pieces and does not look a string up.

## Rendering untrusted text

Escaping and the reading of approval payloads are the Rust core's ([work out each screen's content in Rust](implementation-plan.md#2-work-out-each-screens-content-in-rust)), from `bravebot_core::invisible` and LAYER-3's marking rules, so neither platform keeps a copy. Native marking and label drawing are tested on each platform, since the desktop's DOM tests do not cover them ([LAYER-5](../../specs/layering.md#LAYER-5)).

## Dependencies

Each shell's dependencies are reviewed under [decision 9](decisions-and-tradeoffs.md#9-mobile-dependencies-and-builds) when it lands, and recorded in [app-dependencies.md](app-dependencies.md). The shells use the platform's own UI libraries, with no navigation library, UI kit or state framework beyond them.

The Android app is a Gradle project in `apps/android` with a debug and a release build type and four modules. `:core` is plain Kotlin for the JVM, so no Android class is on its classpath and the build refuses an `android.` import in it. `:session` is an Android library that holds what comes from Rust: the generated Kotlin bindings and the native libraries. `:ui` draws the screens with Jetpack Compose and Material 3 from what the bindings give, and calls no Android service: the device's language and the session's actions are interfaces in `:core`. `:app` is the application and is kept as small as the application allows: the manifest and its resources, the activity that wires the pieces together by hand, the signing and the build types. No module depends on `:app`, and `contrib/check-android-modules.py` holds that shape. The debug build carries the replay transport and leaves its window open to screenshots and recordings, so a developer or an agent can see it run; the release build has neither, and its window is secure. Gradle builds the Rust client and writes the Kotlin bindings through `contrib/android-rust.py`, so none of them is committed, and `make check-android` builds, lints and tests both build types without a device.
