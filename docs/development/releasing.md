# Releasing

Reproducible cross-platform binaries are built in a pinned container, so the same artifact
comes out on any host:

```sh
make all-platforms
```

## Publishing a version

Two steps to name the version, then publish the signed binaries, the npm packages and
the package manifests. The release pipeline builds the signed binaries and publishes
the GitHub release; the npm packages publish automatically when that release is
published. `make publish-npm` remains the manual retry. Each step can wait days after
the tag.

```sh
make bump-version BUMP=bugfix   # or minor, major
# review the commit it made, land it on main
make github-release
# later: the release pipeline with UPLOAD and RELEASE
# then the npm packages publish automatically; retry with make publish-npm TAG=v<version>
# later: make package-manifests TAG=v<version>
```

Before it changes anything, `bump-version` warns and asks whether to go on when any of these hold:

- open issues carry the `release-blocking` label, which it lists with their links;
- a translation is missing messages, counted per locale from `contrib/untranslated-messages.txt`;
- the peer-advisories skill last ran more than seven days ago. The date is the newest run the
  skill recorded in a comment on [#1901](https://github.com/brave/bravebot/issues/1901), written by
  a person with write access, and the warning says it came from there. Where there is no such
  comment yet or `gh` cannot read it, the date is the last commit to `docs/peer-advisories-vetted`
  and the warning says so.

The checks are in `contrib/release-preflight.py` and use no model. Answering `n`, or running without a
terminal, stops the bump, and `make bump-version BUMP=bugfix YES=1` goes on without asking. The
ledger's commit date is only a lower bound on when the advisory check last ran, because a run that
finds nothing new commits nothing, which is why the comment is preferred.

`bump-version` rewrites the version in `Cargo.toml`, `Cargo.lock`, `fuzz/Cargo.lock`, `package.json`,
`ui/package.json` and `packages/sdk/package.json`, commits exactly those as
`Bump version to <version>`, and stops there: nothing is pushed and nothing is tagged. It refuses
if any of them is already modified, rather than committing changes it did not write, and it
runs `make check-versions` before committing, so a bump that misses one fails there rather than
at the tag. `github-release` refuses to tag unless the tree is clean, every file that states the
version agrees, and HEAD is `main` at the release remote's `main`, then pushes `v<version>` there.

The desktop application is packaged from `ui/package.json`, so its version is the one the app
bundle carries and the one the About window shows beside the agent build. It is the same release:
the app ships an agent build rather than versioning separately. `make check-versions` is what
holds the six together, and CI runs it, so a manifest left behind fails the pull request that
left it rather than the release weeks later.

**The release remote.** `origin` by default, which is right for a clone of this repository and
wrong for a clone of a fork of it, where `origin` names the fork. A tag pushed to a fork is one
the releases page never sees, and the tag ruleset here refuses an update or a deletion, so the
mistake cannot be corrected in place: the version has to be bumped again. A clone whose `origin`
is a fork names the remote that is not, once:

```sh
git config bravebot.releaseRemote upstream
```

`github-release` fails before tagging if no remote by that name exists.

The tag push does not publish binaries. GitHub Actions still builds and tests on the tag, and the
tag is the only push that runs the `Verus` job, which takes over an hour (see
[verification.md](verification.md#what-the-checks-hold)). A release pipeline run does not wait for
it, so before tagging confirm that the latest `Verus nightly` run on `main` passed, or dispatch the
`CI` workflow on `main` and wait for its `Verus` job.
Signed, configured assets are built, notarised, and uploaded by the release pipeline with
`UPLOAD` and `RELEASE` enabled. It builds the tip of the branch it is given. A RELEASE run refuses unless tag `v<version>` from `Cargo.toml` already exists and
points at that commit, then creates a GitHub release of that name and attaches the signed
binaries plus the `.sha256` files written after signing. `gh release create` fails if that
release already exists.

Publishing that final GitHub release starts `publish-npm.yml` automatically. GitHub runs the
workflow file at the tagged commit, which checks out that tag and publishes seven packages. A
prerelease or draft is refused. The packages are:
`@brave/bravebot-<platform>-<arch>` for each of the six platforms, each holding that platform's
binary, and then `@brave/bravebot`, which lists the six as `optionalDependencies` at its own
version and holds no binary. `make publish-npm TAG=v<version>` is the manual retry: it reruns the
failed jobs of the release-event run for the tag. There is no dispatch, and a bad build needs a
new patch version. A rerun is allowed for 30 days; after that, publish a new patch version.
Without `TAG` the target takes the latest GitHub release rather than the version in the tree,
which may already be bumped past it. The workflow, not the target, refuses a tag that does not
match its tree or a release missing an asset. OIDC trusted publishing; there is no `NPM_TOKEN`,
and the trusted publisher on npmjs.com must name that workflow file, and the `npm-publish`
environment, for each of the seven packages. The environment has a required reviewer, so a
release event is followed by an approval from a second maintainer
([branch-protection.md](branch-protection.md#the-npm-publish-environment)).

The release must be published as a draft with a PAT or a GitHub App token: `GITHUB_TOKEN` does not
start the workflow. Immutable releases are a required repository setting; if a release is
published before its assets, the asset check fails and the fix is a new patch release.

A trusted publisher can be added only to a package that exists, so a platform package name the
registry has never held is created first. Log in with `npm login` as a maintainer who can publish
under `@brave`, then run `make npm-bootstrap`. It publishes a placeholder, `0.0.0-bootstrap` under
the `bootstrap` tag, for each platform package the registry lacks, and prints the npmjs.com page
for each. On each page add a trusted publisher: GitHub Actions, repository `brave/bravebot`,
workflow `publish-npm.yml`, environment `npm-publish`. This is needed once per new package name, not
once per release, and `make npm-bootstrap` does nothing when every name exists. The publish
workflow's release job runs the same check before the platform jobs, and `make publish-npm` stops
before it reruns; both fail when a platform package is missing
([RELEASE-21](../specs/releases.md#RELEASE-21)).

Each platform package is built by `npm/scripts/stage-platform-package.js` on a runner of that
platform's own kind. It verifies the binary against its published `.sha256` before writing it, and
then its signature: the `.sha256` on Linux, the code signature on macOS and Windows. `install.sh`
does the same when it runs, except on Windows, which it does not install, and `install.ps1` does
the same for Windows alone. Installing the npm
package runs no script and checks nothing itself. A rerun after a partial failure publishes
the packages that are missing and skips the ones the registry already has.

After the release pipeline has created that GitHub release, `make package-manifests TAG=v<version>` downloads
the macOS and Windows `.sha256` files from it and runs `contrib/package-manifests.py`, which writes
`dist/packages/Casks/bravebot.rb` and the three WinGet manifests under
`dist/packages/manifests/b/Brave/Bravebot/<version>/`. It refuses a tag that is not `v` plus the
tree's version and any missing or malformed digest, and writes nothing then. Opening the change
against the Homebrew tap and `microsoft/winget-pkgs` is done by hand with those files; nothing here
holds a credential for either, and neither package verifies a signature when it installs
([RELEASE-18](../specs/releases.md#RELEASE-18)).

`BRAVEBOT_ALLOW_UNCONFIGURED_BUILD` is set in GitHub Actions so forks and PRs compile without
secrets. Jenkins does not set it on an upload, so a missing credential fails the release
instead of shipping a binary that cannot reach the backend.

Darwin binaries are codesigned and notarised, Windows binaries are Authenticode-signed, and
`install.sh`, `install.ps1` and the platform package script hold each to that: the Developer ID team
`KL8N8XSYF4` on macOS, the signer `Brave Software, Inc.` on Windows. A change of certificate or team
has to be made in `install.sh`, `install.ps1` and `npm/scripts/stage-platform-package.js` before the
first release signed by the new one is published, or installs and publishes of it are refused. The commands for checking a download by hand are on the
[install page](../website/docs/install.md#check-a-download-by-hand).

## The desktop application

```sh
make darwin-arm64 darwin-amd64 strip
make app-release
```

The third family of artifact, and the one the tag does not produce. macOS gets a disk image per
architecture, Linux a `.deb` and an `.rpm` per architecture from
[the Linux packages](#the-linux-packages) below, and Windows an installer per architecture from
[the Windows installers](#the-windows-installers).

`app-release` runs on a Mac of either architecture and needs no Rust toolchain. It packages the app
once per architecture from what the cross-build left in `dist/`, and writes a disk image for each:

| Reads | Writes |
| --- | --- |
| `dist/bravebot-rpc-darwin-arm64`, `dist/bravebot-ui-files-darwin-arm64`, `dist/bravebot-acp-darwin-arm64`, `dist/session-wasm-darwin-arm64/` | `dist/bravebot-app-darwin-arm64.dmg` |
| `dist/bravebot-rpc-darwin-amd64`, `dist/bravebot-ui-files-darwin-amd64`, `dist/bravebot-acp-darwin-amd64`, `dist/session-wasm-darwin-amd64/` | `dist/bravebot-app-darwin-amd64.dmg` |

Those three executables are the agent the app talks to, its secure file helper, and the ACP server
an editor starts. `dist/session-wasm-<os>-<arch>/` is the WebAssembly session client the app's main
process loads: the module and its loader that `contrib/Dockerfile.cross` builds in each image with
`ui/scripts/build-session-wasm.sh`, and `make darwin-arm64` and the other cross-builds copy out
beside the executables. It is the same bytes in every image, so the packaging target refuses to build
if the copies for the architectures it packages differ, and it copies one to `dist/session-wasm/`,
where the main process's build reads it. It is built for `wasm32-unknown-unknown`, which has no
platform's toolchain, and a build with no `dist/session-wasm-<os>-<arch>/` stops with the name of
the `make` target that makes it. A Mac
cross-build writes them beside the CLI and `make strip` strips them with it, so the agent inside
the app is the build the CLI asset on the same release page is. They go into the images and are not
assets of their own, so `make checksums` leaves them out. Each image holds
`Brave Bot.app`, a link to `/Applications`, and the Electron and Chromium licence files.
`ui/package.json` states the app's version, which is the version above, so the app names the
release it ships an agent build of. Its bundle id is `com.brave.bravebot`: macOS keys privacy
grants and keychain items on it, so it stays the same across releases.

The app is fused and not signed. The fuses turn off `ELECTRON_RUN_AS_NODE`, `NODE_OPTIONS` and
`--inspect`, each a way to make the signed binary run code that is not the app's, and turn on
asar integrity validation and loading only from the asar. Fusing rewrites the Electron binary,
which a signature covers, so it comes first, and `app-release` is two steps with the signing
between them:

```sh
make app-bundles   # ui/dist/Brave Bot-darwin-arm64/ and ui/dist/Brave Bot-darwin-x64/
# sign and notarise each Brave Bot.app
make app-dmg       # dist/bravebot-app-darwin-<arch>.dmg, then sign and notarise those
```

`app-bundles` runs on any host, Linux included, so the bundles can be built away from the machine
that signs them. A bundle built off a Mac differs in two ways. Its Electron framework has no valid
signature, because setting the fuses breaks the one Electron ships it with and only `codesign`
restores it, so an arm64 bundle does not start until it is signed. And it has no asar integrity
digest, which the packager writes only on a Mac. `app-dmg` needs a Mac for `hdiutil`.

`app-bundles` downloads what it builds from: the packages in `ui/pnpm-lock.yaml`, and an Electron
zip per architecture. To build without network, first run `contrib/download-app-dependencies.sh`
with network. Then pass the directory it filled to `app-bundles`, or to `app-tars` below. It holds
what the Windows bundles need as well, for `app-bundles-windows` and `app-tars-windows`:

```sh
mkdir ui-files && cp ui/package.json ui/pnpm-lock.yaml ui/pnpm-workspace.yaml ui-files/
contrib/download-app-dependencies.sh ui-files downloads   # with network
make app-tars APP_DOWNLOADS=downloads                     # without
```

The release build works this way, so that it never runs bravebot's code with network. The
comment at the top of the script explains the rules the script must follow for that.

The three executables in `Contents/Resources/` have to be signed on their own before the app is:
`codesign --deep` does not look there, and notarisation rejects an unsigned one.

`contrib/sign-mac-app.py` does that signing and makes the disk image, for one bundle at a time:

```sh
make app-tars      # app-bundles, then ui/dist/bravebot-app-darwin-<arch>.tar
SIGN_IDENTITY=... APPLE_ID=... APPLE_ID_PASSWORD=... APPLE_TEAM_ID=... \
  python3 -I contrib/sign-mac-app.py ui/dist/bravebot-app-darwin-arm64.tar \
  dist/bravebot-app-darwin-arm64.dmg
```

It signs every executable and bundle in the app from the inside out, with the hardened runtime and
a secure timestamp, and gives only the app and its helper apps the JIT entitlement Electron needs.
It then notarises, staples and assesses the app, puts it in a disk image laid out as `app-dmg` lays
one out, and signs, notarises, staples and assesses the image. It fails unless the notary service
answers `Accepted` for each submission and `spctl` reports the source `Notarized Developer ID`.

`SIGN_IDENTITY` names a Developer ID Application identity in the keychain search list. `APPLE_ID`,
`APPLE_TEAM_ID` and `APPLE_ID_PASSWORD` are the Apple ID, the team and the app-specific password of
the account that submits to Apple's notary service. The script passes each value only to the tool
that needs it, as an argument: the identity to `codesign` and the account to `notarytool`. It
removes all four variables from the environment of every tool it starts. While `notarytool` runs,
any process on the machine can read its arguments, the password among them. Without a terminal to
ask on, `notarytool` takes the password of an Apple ID only as an argument or from a profile stored
in the keychain beforehand, and the script does not use such a profile.

The script is self-contained, so that it can run without the rest of this repository: one file
that imports only the standard library of the Python macOS ships, embeds its entitlements and calls
Apple's tools by their absolute paths.

The script treats the tar as untrusted. The code that builds the bundle decides what is in the tar,
and that code should not get access to the signing identity, which the script has. The script reads
the tar with its own code rather than with `tar`, which also takes other archive formats and starts
a decompressor it finds on `PATH`. The script's own code does not decompress, so the tar must not
be compressed. It also must not hold the `._<name>` files that the `tar` of macOS adds for files
with extended attributes: the script cannot tell them from any other file that does not belong in
the bundle, and refuses the tar. `make app-tars` builds the bundles as `make app-bundles` does and
then writes a tar of each bundle. Each tar meets both conditions, on a Mac as on Linux. The tars
are written beside the bundles in `ui/dist/` and not in `dist/`, which holds the release assets.
The target needs no credential, so it can run before the signing identity is made available.

The script refuses a tar that holds anything but regular files, directories and symbolic links. It
refuses a tar whose top level is not the one directory that `make app-bundles` writes for an
architecture, with the app and the licence files in it. And it refuses a tar with a link that leads
out of that directory.

`codesign` signs whatever file the `Info.plist` of an app or framework names as its executable,
wherever on the machine that file is. The script therefore runs `codesign` under `sandbox-exec`,
which lets `codesign` write only to a temporary directory that the script makes. It also stops if
`codesign` then reports an executable that is outside what it was given to sign.

`contrib/sign-mac-app-selftest.py` runs the script against stand-ins for Apple's tools. On a Mac,
it also gives the real `codesign` an app or framework whose `Info.plist` names a file outside it,
and checks that the file is not signed.

Nothing in this repository runs any of it: no CI job packages the app and the tag does not
either. Like `make strip` and `make checksums`, the targets state the format and the release job
consumes it.

`make app-bundle` is the same app for the machine it runs on, from this checkout's own release
build rather than from `dist/`, left in `ui/dist/` with no image. It refuses a build with no
backend credentials in it, which the front end's own `pnpm run bridge` allows on purpose: a bundle
built from an unconfigured shell starts, lists sessions, opens them, and fails at the first
inference request, and Finder loads no shell configuration for the person who would then report
that. So the credentials have to be in the environment `make` runs in, as they are for the
cross-builds above.

### The Linux packages

```sh
make linux-amd64 linux-arm64 strip
make app-release-linux
```

On a Linux host, and needing no Rust toolchain. It packages the app once per architecture from
what the cross-build left in `dist/`, and writes two packages for each:

| Reads | Writes |
| --- | --- |
| `dist/bravebot-rpc-linux-arm64`, `dist/bravebot-ui-files-linux-arm64`, `dist/bravebot-acp-linux-arm64`, `dist/session-wasm-linux-arm64/` | `dist/bravebot-app-linux-arm64.deb`, `dist/bravebot-app-linux-arm64.rpm` |
| `dist/bravebot-rpc-linux-amd64`, `dist/bravebot-ui-files-linux-amd64`, `dist/bravebot-acp-linux-amd64`, `dist/session-wasm-linux-amd64/` | `dist/bravebot-app-linux-amd64.deb`, `dist/bravebot-app-linux-amd64.rpm` |

Both architectures are packaged on one host. `@electron/packager` downloads the Electron runtime
for the architecture it is asked for, and `dpkg-deb` and `rpmbuild` archive a finished tree rather
than executing anything in it, so neither step needs the machine the package is for. Each tool
runs in a container pinned by digest, as the cross-build is: `make check-security` fails on one
named by a tag.

**Why a package and not a tarball.** Chromium's sandbox. Where unprivileged user namespaces are
unavailable, which Ubuntu 24.04's AppArmor policy makes the default, Electron falls back to its
setuid helper and aborts at start unless `chrome-sandbox` is owned by root with mode 4755. An
installer can set that and something a person unpacks themselves cannot, which would leave
`--no-sandbox` as the way to start it. That is not a supported way to run an agent.

What the packages install:

| Path | |
| --- | --- |
| `/opt/brave-bot/` | the bundle, with `chrome-sandbox` setuid root |
| `/usr/bin/brave-bot` | a symlink to the executable inside it, whose name has a space |
| `/usr/share/applications/brave-bot.desktop` | the launcher entry, running that symlink |
| `/usr/share/icons/hicolor/<n>x<n>/apps/brave-bot.png` | `build/icons/`, the app's icon at each size a theme looks in |
| `/usr/share/icons/hicolor/scalable/apps/brave-bot.svg` | `build/icon.svg`, the drawing those were rendered from, for a desktop that reads one |

`ui/scripts/linux-package.mjs` writes that tree and both package descriptions, so the layout is
the same whichever format was installed, and `make app-packages-linux` is only the packing. The
runtime dependencies are declared there, in each distribution's names: Ubuntu 24.04's 64-bit time
transition renamed several of them, so those are named as alternatives and a package built for one
release still installs on the other.

`brave-bot` is the package name in both formats. Upgrades and conflicts key on it, so like the
macOS bundle id it is fixed by the first release. It is not the CLI's `bravebot`, which
[the CLI packages](#the-cli-packages) below ship as a package of its own.

The packages are fused and unsigned, as the Mac bundles are. Signing them, and an apt or dnf
repository to serve updates from, are issue #770; the app has no updater on any platform.

**What is not checked here.** Installing one. That needs a virtual machine of each supported
release, because a container shares the host's kernel and AppArmor policy and so cannot exercise
the sandbox the packages exist for. On a machine of each, the package has to install, start from
its launcher with the sandbox on, start its agent, ignore `ELECTRON_RUN_AS_NODE`, `NODE_OPTIONS`
and `--inspect`, and uninstall cleanly.

### The CLI packages

```sh
make linux-amd64 linux-arm64 strip
make cli-packages-linux
```

Packages for the CLI, one per architecture under the name `bravebot`, from the same binaries the
releases page publishes. It reads `dist/bravebot-linux-<arch>` and writes
`dist/bravebot-linux-<arch>.deb` and `dist/bravebot-linux-<arch>.rpm` for amd64 and arm64, on a
Linux host and needing no Rust toolchain. The payload is the one binary at `/usr/bin/bravebot`,
and those four names are the ones the publish job uploads.

A target packs each format where its tool is: `cli-packages-linux-deb` where `dpkg-deb` is, and
`cli-packages-linux-rpm` where `rpmbuild` is. Neither starts a container of its own, so each can
run inside one. `cli-packages-linux` runs each in the digest-pinned container the app's packages
use, described under [the Linux packages](#the-linux-packages) above.

The dependencies declared are the binary's own, from its dynamic section: `libm`, `libc`,
`libpthread` and `libdl`, all of them `libc6` on Debian and `glibc` on Fedora, required at version
2.30 or newer in both formats, the newest symbol version either architecture asks for. Nothing
from the Electron dependency list the app declares is copied, since none of it is needed. The
package files carry no signature of their own. Each is published with its `.sha256` and the
signature on that checksum, as the Linux binaries are, so a download can be verified before it
is installed. The repositories that serve them are described next.

#### The apt and dnf repositories

This tree builds the packages and gives the install instructions in the README and on
[the install page](../website/docs/install.md#debian-ubuntu-and-fedora-packages). The publish job
in devops generates the repositories over them, signs them with the release key of
[RELEASE-14](../specs/releases.md#RELEASE-14) and uploads them
([RELEASE-22](../specs/releases.md#RELEASE-22)), as it does for the binaries. Nothing in this tree
writes, signs or uploads a repository. The job is tracked in
[#3459](https://github.com/brave/bravebot/issues/3459).

The repositories are published at `https://bravebot-apt-release.s3.brave.com` and
`https://bravebot-rpm-release.s3.brave.com`. The apt repository is `dists/stable` with a signed
`Release`, served as `InRelease` and `Release.gpg`. The dnf repository is a tree per architecture
with a signed `repomd.xml`, and its rpms are signed with the release key. The install instructions
fetch `bravebot-archive-keyring.gpg` and `bravebot.sources` from the first host and `bravebot.repo`
from the second. A change to the host, the key or those file names changes the README, the install
page and `crates/cli/tests/release_instructions.rs` with it.

**What was checked.** On 2026-11-01 the served files were fetched and read. `bravebot.sources` has
`Suites: stable`, `Components: main`, `Architectures: amd64 arm64` and
`Signed-By: /usr/share/keyrings/bravebot-archive-keyring.gpg`. `dists/stable/Release` has
`Suite: stable`, `Codename: stable` and `Architectures: amd64 arm64`, and `InRelease`, `Release.gpg`
and both `Packages` files are served. The keyring and `bravebot-release.asc` each hold one key,
with fingerprint `13F28F0405C49B0B232DBA1BC1E827646A2DE416`. `bravebot.repo` has `gpgcheck=1`, a
`gpgkey` of `https://bravebot-rpm-release.s3.brave.com/bravebot-release.asc` and a `baseurl` of
`https://bravebot-rpm-release.s3.brave.com/$basearch`, and `repomd.xml` and `repomd.xml.asc` are
served for `x86_64` and `aarch64`. The deb and the rpm require `libc6 (>= 2.30)` and `glibc >= 2.30`.
The apt source is a `stable` suite and not the flat `Suites: ./` form.

**What is not checked here.** That `apt` and `dnf` install the package from the published
repositories. No run has been made: the machine this was written on had no container runtime, so
`contrib/linux-install-check.sh` has not been run either. The result of a run is recorded in
[#3466](https://github.com/brave/bravebot/issues/3466).

**The install check.** `make linux-install-check`, or `contrib/linux-install-check.sh`, runs the
install page's apt and dnf steps in a clean container of each release the page lists (`debian:12`,
`debian:13`, `ubuntu:22.04`, `ubuntu:24.04`, `ubuntu:26.04` and `fedora:44`), on amd64 and arm64. It
reads the two blocks from the page, so a change to the page changes what it runs. In each container
it installs the prerequisites the page names for a minimal image (`curl`, `gpg` and
`ca-certificates` on a Debian or Ubuntu image, `curl` and `gnupg2` on a Fedora image that lacks
them), runs the page's steps as root with a `sudo` that runs its arguments, and checks that the
key's fingerprint is `13F28F0405C49B0B232DBA1BC1E827646A2DE416` (on dnf, the key at the `gpgkey` of
`bravebot.repo`), that `apt update` reports no `NO_PUBKEY`, `not signed` or `Architectures` warning,
that `bravebot --version` runs, and that the package removes and leaves no `/usr/bin/bravebot`. It
prints one line per image and architecture: `PASS`, `FAIL`, or `SKIP` where the host cannot run that
architecture (no qemu binfmt for it). With no `docker` or `podman` that answers `info` it prints
`skipped` and exits 0, so a host without one does not fail; a cell that runs and fails exits 1.
`--dry-run` prints the images and the script each runs, with no runtime. It is not a `check-*`
target and no workflow runs it, because it needs a container runtime and the network. The Fedora
release is the one the install page names, and `FEDORA_RELEASE` runs another.

The Fedora release was chosen without a run. Fedora 44 has an amd64 and an arm64
image, and it is newer than 42, which receives no updates, and than 43. Its support period is the
vendor's and is not checked here. When a Fedora release stops receiving updates, change `Fedora 44`
on the install page to one that still does, and `crates/cli/tests/release_instructions.rs` follows
the page.

### The Windows installers

```sh
make windows-amd64 windows-arm64 strip
make app-release-windows
```

It packages the app once per architecture from what the cross-build left in `dist/`, and writes an
unsigned installer for each:

| Reads | Writes |
| --- | --- |
| `dist/bravebot-<name>-windows-arm64.exe` | `dist/bravebot-app-windows-arm64-setup.exe` |
| `dist/bravebot-<name>-windows-amd64.exe` | `dist/bravebot-app-windows-amd64-setup.exe` |

for `<name>` `rpc`, `ui-files`, `acp`, `desktop-setup` and `desktop-launcher`. The first three go
into the bundle, as on the Mac. The other two are the installer's setup program and launcher, from
`crates/windows-setup`. The Windows cross-build writes all five beside the CLI, `make strip` strips
them with the rest, and `make checksums` leaves them out of the assets.

It runs on any host, and the release runs it on Linux. Everything platform-specific about a Windows
bundle is the icon and the version resource in `Brave Bot.exe`, which `@electron/packager` writes
with resedit, a JavaScript library. And the installer is not written by an installer framework: it
is the setup program with the app appended to it, which `contrib/sign-windows-app.py` does in Python.

It takes three steps, with the signing in the last:

```sh
make app-bundles-windows   # ui/dist/Brave Bot-win32-arm64/ and ui/dist/Brave Bot-win32-x64/
make app-tars-windows      # ui/dist/bravebot-app-windows-<arch>.tar, each bundle with the setup program and launcher
contrib/sign-windows-app.py ui/dist/bravebot-app-windows-<arch>.tar bravebot-app-windows-<arch>-setup.exe
```

The release runs the script on a Windows node with signtool, and `make app-release-windows` runs it
with `--unsigned`. It reads the tar as untrusted, and signs every PE in it: `Brave Bot.exe`, Electron's
DLLs, the three executables in `resources/`, the launcher, and a copy of the setup program. It
appends them to the setup program as its payload and signs that too. The installer leaves the
signed copy behind to uninstall with, so everything an install leaves is signed. The script's
docstring states the payload's format, and `crates/windows-setup/src/payload.rs` reads it.

**What the installer does.** `crates/windows-setup` states all of it:

| | Per user | For the machine |
| --- | --- | --- |
| Install root | `%LOCALAPPDATA%\BraveSoftware\Brave Bot Desktop\Application` | `%ProgramFiles%\BraveSoftware\Brave Bot Desktop\Application` |
| Apps list entry | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\BraveSoftware Brave Bot Desktop` | the same under `HKLM` |
| Start menu entry | `Brave Bot Desktop`, for the user | `Brave Bot Desktop`, for every user |

Run as it is, the installer installs for the user, with no administrator prompt, and starts the app.
`--system-level` installs for the machine, which needs an administrator: run without one, the
installer runs itself again as an administrator, which shows the UAC prompt, as Chrome's does. It
does not start the app, which would then run as an administrator too. `--silent` shows nothing and
starts nothing, which is how Chromium's updater runs an installer, and how Intune or SCCM can.
`--uninstall` uninstalls, which leaves the app's data and `~/.bravebot` where they are. It changes
nothing while the app runs, and says to close it first. Like Chrome's, it first moves its own
executable to a temporary directory, since Windows does not let it remove the directory it runs
from, and starts nothing from there.

Each version is installed into its own directory in the install root, and the launcher beside them,
`Brave Bot.exe`, starts the active one. So an update installs while the app runs, and the next start
runs the new version. The older version's directory goes once nothing runs from it, at the next
install. The root also holds a copy of the active version's `bravebot-acp.exe`, which each install
replaces, so the path in an editor's settings stays the same across updates. A server an editor has
open goes on running, and a later install removes its file. The Start menu entry carries
`com.brave.bravebot` as its AppUserModelID, which the app sets for itself too, so that Windows takes
the windows of every version for the entry's.

The first release fixes the install root, the Apps list key and the AppUserModelID, like the macOS
bundle id and the Linux package name: an installer that changes them installs a second copy beside
the first.

The payload is compressed, since the installer is what a person downloads. The format can also store
it uncompressed, which an update served through Chromium's updater would use: the updater patches the
last payload it downloaded into the new one, and a binary diff finds the executables only in an
uncompressed payload.

**What CI checks.** CI's `Windows installer` jobs build one installer each, per architecture, on
Linux with `make app-release-windows` from the cross-built executables. `Install on Windows` installs
each on a hosted runner of its own architecture, `windows-latest` and `windows-11-arm`, with
`ui/scripts/check-windows-install.mjs`. The install is silent, per user and then for the machine, its
Apps list entry is the one for its scope and the only one, and the installed files are the bundle's,
byte for byte. The Start menu entry starts the app, and the app starts its agent. Started with
`ELECTRON_RUN_AS_NODE=1`, with a `--require` in `NODE_OPTIONS`, or with `--inspect`, the app ignores
each and starts as usual. An update installs while an older version and its `bravebot-acp.exe` run
and leaves both running, and the install after they have stopped removes them. Uninstalling while the
app runs changes nothing. Uninstalling removes the install and the Start menu entry, and leaves the
app's data and `~/.bravebot` in place.

What that cannot show. A runner's account is an administrator, so no prompt could appear either way:
that the per-user install needs none shows only in where it installs, and the relaunch as an
administrator for the machine never happens. The installers are unsigned.
And no release carries an installer yet, so the older version is an install of this build that the
check renames; once a release carries one, the job can update from that.
