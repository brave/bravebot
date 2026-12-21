# Reaching the host from a phone

Status: the host's readiness check is built ([HOST-17](../../specs/local-host.md#HOST-17)), except its attestation report; the rest is a proposal. It records what stops a paired phone from reaching `bravebot-host --listen`, measured on 2026-12-01 with a Samsung Galaxy S22 and an iPhone 18 Pro against a server on a Mac, except where a row says otherwise ([decision 20](decisions-and-tradeoffs.md#20-the-phone-connects-over-tls-with-pinned-keys)), and plans a readiness check on the host and walkthrough screens on the phone and the desktop for each. Development-only steps, such as trusting a developer profile, are not product concerns and are not listed.

## What stops a connection

| Where | What happens | What the person sees today |
|---|---|---|
| macOS application firewall | With the firewall on, the first incoming connection to a program asks once whether to allow it. A declined or dismissed prompt leaves a rule that blocks the program, and later connections are reset before they reach it. A connection from the same Mac is not filtered, so the host's own test of its address passes while every phone fails. | The phone fails with "connection reset by peer". The host logs nothing, because the connection never reaches it. |
| macOS firewall rule identity | The rule belongs to the program as macOS identifies it. A signed release keeps its rule across updates; a build that is not signed, or is signed again by another key, can be asked about again or blocked. | A phone that worked stops working after an update. |
| Linux firewalls (`ufw`, `firewalld`, `nftables`) | A default-deny rule drops the listener's port. Reading the rules needs root. | The phone's connection times out. |
| iOS local network permission | An app must be allowed to reach the local network. The first connection shows the system prompt. While the prompt is open, and after it is declined, Network.framework holds the connection in its waiting state with the path unsatisfied rather than connecting. | A client that treats the waiting state as a failure gives up at once and reports "network is down" (POSIX 50) though the network is up; the probe did this. |
| Android local network permission | Android 17 and later gate local network access behind the `ACCESS_LOCAL_NETWORK` permission; earlier versions do not. This row is from the platform's rules, not from the phones measured. | The connection fails until it is granted. |
| No route from the phone | The phone is on another network, on mobile data, or on a Wi-Fi network that isolates clients from each other. iOS has no USB port forward that a phone-started connection can use. | The connection times out. |
| A phone with no secure lock screen | On Android a key that requires authentication cannot be made, as measured ([decision 20](decisions-and-tradeoffs.md#20-the-phone-connects-over-tls-with-pinned-keys)). On iOS the Keychain class that needs a passcode is expected to refuse the records the same way (not measured). | Pairing cannot start. |
| A phone with no biometric enrolled | The keys need one ([decision 25](decisions-and-tradeoffs.md#25-an-authenticated-control-phone-answers-as-the-person)). | Pairing cannot start. |

Each of these reaches the phone's core as a connection refused or reset before the handshake, or a timeout, which decision 21 retries on a growing wait (on Android, and on iOS once the visit's authentication context is no longer accepted, at the person's next action, decision 25) and, past a bound, reports as "the host may have restarted or revoked this phone". That wording is wrong for a firewall or a missing permission, so the phone and the host need to say which of these it is where they can tell.

## The host's readiness check

The host checks what it can read without changing anything, and says what to do about each problem in words. It never changes a firewall rule or a system setting: those need an administrator and are the person's to decide. It runs:

- when `--listen` starts;
- when the person types `pair`, before the invitation is shown, since a pairing that cannot connect wastes the pairing window;
- when the person types `check`, alongside the host's other typed commands (`pair`, `confirm`, `devices`, `approve`, `revoke`).

It reports, one line each, in lines that begin `check:`; a line that is a defect begins `check: problem:`:

1. **The address.** The address the listener holds, and whether it is loopback, a private network address or a tailnet address. A loopback address cannot be reached from a phone, so the firewall and Tailscale are not read for it. Which interface carries the address is not reported.
2. **The macOS firewall.** Whether the application firewall is on, and whether it blocks this program or has no rule for it yet, read with `socketfilterfw --getglobalstate`, `--getappblocked` and `--listapps` for the host's own path, which need no administrator. A block is reported with the steps to allow the program in System Settings → Network → Firewall → Options. No rule yet is reported as a note that the first phone that connects makes macOS ask, and that the answer to give is Allow. Block-all, which blocks every program whatever its rule says, is reported as a problem, read with `--getblockall`.
3. **Linux firewalls.** That the rules cannot be read without root, with the commands that allow the listener's port in `ufw` and `firewalld`, and a mention of `nftables`; which firewall the system uses is not detected.
4. **Tailscale.** Where the address is a tailnet address, that Tailscale is running and holds it.
5. **Attestation.** Whether the host can reach Google's attestation revocation list, and the age of the copy it holds in memory, which an Android pairing may use for 7 days ([decision 25](decisions-and-tradeoffs.md#25-an-authenticated-control-phone-answers-as-the-person)). Reaching Apple's attestation service is the iPhone's, so the phone reports that.

The check cannot see a phone's network or permissions, and says so. A host self-test of its own address proves only that it is listening, because the macOS firewall does not filter a connection from the same Mac, so the check does not report such a test as reachability.

Whether this is also a `doctor` command elsewhere, for example `bravebot doctor` in the terminal UI checking the host and the other front ends together, is left to the step that builds it; the checks above are the host's either way.

## Walking a person through it

**On the host and the desktop.** The pairing screen of the desktop prototype window ([desktop-prototype.md](desktop-prototype.md)) shows the readiness check before the QR code, with each problem as a step and a button that runs the check again. The terminal shows the same lines before the invitation. A blocked firewall is the step most people meet, so its wording names the program as System Settings shows it.

**On the phone.** The phone tells the cases apart where the platform says why:

- On iOS a connection in the waiting state is not a failure. While the local network prompt is open the app keeps the connection waiting and connects once the person allows it; it treats "network is down" seen at that moment as the prompt pending, not as the network. Only when the path reports the permission denied (`NWPath.unsatisfiedReason` is `.localNetworkDenied`) after the person has answered does the app show a screen that explains it and opens Settings. The iPhone app tests a first connection made while the prompt is open, which must connect after Allow.
- Android 17 and later report the missing permission at the request, and the app asks for it with the same explanation.
- A connection reset or refused before the handshake, with the permission granted, is shown as "the computer running Bravebot did not accept the connection" with the host-side steps: check that the host is running with `--listen`, that its firewall allows it (the host's `check` says), and that both are on the same network or tailnet. This replaces decision 21's "may have restarted or revoked this phone" until the bound passes.
- A timeout is shown as "no route to the host" with the network steps.
- No secure lock screen, or no biometric enrolled, is shown at pairing and on every later return to the app, with a button to the platform's settings for it. The screen says that a biometric is a requirement of using Bravebot on a phone, not a preference, and that the passcode alone cannot be used instead ([decision 25](decisions-and-tradeoffs.md#25-an-authenticated-control-phone-answers-as-the-person)).
- A failed attestation at pairing is shown for what it is: on iOS, Apple's attestation service could not be reached, which the phone detects itself; on Android, the phone's bootloader is unlocked, so it cannot pair with a release host, or the host could not reach Google's revocation list and has no copy from the last 7 days. The host sends no reason to the phone (LISTEN-5), so the phone says the computer refused the pairing and that the computer shows why, and the host shows the reason where the person typed `pair`. A paired phone the list later revokes meets decision 21's "no longer accepts this phone" at its next connection, and `devices` on the host shows the reason.
- Keys invalidated by a new biometric enrollment are shown as "pair this phone again", with the steps on the host. On iOS, Face ID or Touch ID turned off for Bravebot in Settings is shown as the requirement-of-use state, naming that setting.

These screens are part of the pairing and connection screens of the Android and iPhone apps, and their wording is checked on the platform where each case can be produced: the firewall by blocking the host on the Mac, the permission by turning it off in Settings.

## What this does not cover

Windows, where the listener is not tested. A Wi-Fi network that isolates clients, which neither end can detect beyond a timeout. Corporate networks and VPNs that block the port. Remote use away from the local network, which Tailscale covers ([decision 15](decisions-and-tradeoffs.md#15-the-host-listens-on-one-chosen-address)) and the plan's demonstration of use away from the desk tests.
