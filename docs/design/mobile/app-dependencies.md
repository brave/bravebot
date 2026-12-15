# Mobile app dependencies

What the phone apps add to the tree, reviewed as [decision 9](decisions-and-tradeoffs.md#9-mobile-dependencies-and-builds) and [DEP-001](../../best-practices/dependencies.md#DEP-001) ask: each addition's direct and transitive crates, their licences, their build scripts and native code, what an install and a build download, and what is and is not verified. Each native app records its own review when it lands, with its Gradle and Swift Package Manager dependencies.

## UniFFI 0.33

UniFFI generates the Kotlin and Swift code a phone app calls the Rust session client through, and the Rust half of each call. It is Mozilla's, under the Mozilla Public License 2.0, the licence of this workspace. It has two parts, which reach different places:

- **The generator** is `bravebot-uniffi-bindgen`, under `uniffi-bindgen/`, a build tool run on a developer's machine or in CI. It reads a built library and writes the Kotlin or Swift code. It is a workspace of its own with its own lockfile, as `fuzz/` is, so no build of the root workspace compiles it: not a release, whose build environment holds the release keys, and not a whole-workspace build, whose feature unification would otherwise carry the generator's features into crates that ship. `make check-mobile` formats, lints and runs it, and `make check-deps` checks its graph.
- **The runtime part** is what a bindings crate in the root workspace compiles into an app library when it depends on `uniffi` with default features off and only `macro-scaffolding` on. The two depend on exactly the same UniFFI release, since the generator reads what that release's macros wrote into the library.

### What the generator does when it runs

It runs `cargo metadata` to find the crates of the library it reads, reads the library's symbols and each crate's `uniffi.toml`, and writes source files. Unless it is told `--no-format`, it formats what it wrote: Kotlin with `ktlint`, and Swift with the first of `xcrun swift-format`, `swift-format`, `swift format` and `swiftformat` that starts, which on a Mac with Xcode is `xcrun swift-format`. It runs `rustfmt` only for its `scaffolding` command, `diff` only for its `pipeline` command, and `rubocop` only to format Ruby, none of which this repository uses. Each formatter is found on `PATH`. The `cargo` it starts is the one `$CARGO` names, which `cargo run` sets, and otherwise the one on `PATH`. Its own code opens no connection, but the `cargo metadata` it starts resolves the whole graph of that library's workspace and downloads any crate it has not seen, unless the generator is given `--metadata-no-deps` or Cargo runs offline (`CARGO_NET_OFFLINE=true`).

### What is compiled into an app library

A crate is compiled for the app's target when the bindings crate reaches it through crates that are not procedural macros:

| Crate | Licence | New to the root workspace | Notes |
|---|---|---|---|
| `uniffi` 0.33.0 | Mozilla Public License 2.0 | yes | the crate the bindings depend on; with `macro-scaffolding` only it re-exports the runtime and the macros |
| `uniffi_core` 0.33.0 | Mozilla Public License 2.0 | yes | converts values across the boundary and runs the futures the platform polls. It has its own `unsafe` code, about 140 sites across its FFI buffers, callback tables and futures, which is the boundary's own work and not generated |
| `uniffi_pipeline` 0.33.0 | Mozilla Public License 2.0 | yes | the generator's stages, which `uniffi` depends on unconditionally. It has no `unsafe`. It holds code that writes temporary files and runs `diff` to show what each stage changed, which the bindings never call |
| `indexmap` 2.14.2 | Apache-2.0 OR MIT | yes | used by `uniffi_pipeline` |
| `anyhow`, `bytes`, `once_cell`, `static_assertions`, `heck`, `tempfile`, `fastrand`, `getrandom`, `rustix`, `linux-raw-sys`, `libc`, `errno`, `bitflags`, `cfg-if`, `equivalent`, `hashbrown` | MIT or Apache-2.0, or both | no | already in the root workspace |

None of the four new crates has a build script or native code. A linker drops what the app never calls, so how much of `uniffi_pipeline` and `tempfile` ends up in the binary depends on the build, but each is compiled for the target and is part of the cost.

### What runs only while a crate compiles

This section and the next name the crates new to the tree. The others they use are already in the root workspace, under the licences and build scripts `make check-deps` already checks there.

`uniffi_macros` and `uniffi_internal_macros` (Mozilla Public License 2.0), `async-trait` (MIT OR Apache-2.0) and `serde_derive` are procedural macros. They run in the compiler, and so do the crates they use, which are in no app library: `uniffi_meta` (Mozilla Public License 2.0), the TOML crates `toml`, `toml_datetime`, `toml_parser`, `toml_writer`, `serde_spanned` and `winnow` (MIT OR Apache-2.0, `winnow` MIT), and `camino` and `fs-err` (MIT OR Apache-2.0). The generator links those same crates into its own binary, since `uniffi_bindgen` uses them as ordinary libraries. `camino` and `fs-err` have build scripts, which check the compiler's version to choose code; neither builds native code or reaches the network.

### What only the generator uses

`uniffi_bindgen`, `uniffi_parse_rs` and `uniffi_udl` (Mozilla Public License 2.0); the template engine `askama` with `askama_derive`, `askama_macros` and `askama_parser`, and `basic-toml`; `goblin`, `scroll`, `scroll_derive` and `plain`, which read a built library's symbols; `clap` with `clap_builder`, `clap_derive`, `clap_lex` and `anstyle`; `cargo_metadata` and `cargo-platform`; `weedle2`, `textwrap`, `smawk`, `codespan-reporting`, `termcolor`, `glob`, `rustc-hash` and `target-lexicon`. Each is MIT, Apache-2.0, or both, apart from `termcolor`, which offers MIT, and `target-lexicon`, below. `target-lexicon` has a build script, which reads the target triple, writes it into a generated `host.rs`, and runs `rustc --version`; it builds no native code and reaches no network. These are in the generator's lockfile, `uniffi-bindgen/Cargo.lock`, and in no build of the root workspace.

Two of them needed an entry in `.config/deny.toml`, which the generator's graph is checked with:

- **`target-lexicon`** is under Apache-2.0 with the LLVM exception, which waives Apache-2.0's conditions for code compiled from it, so it is at least as permissive as Apache-2.0. That licence is added to the allowed list.
- **`basic-toml`** is archived, and RUSTSEC-2026-0374 marks it unmaintained, with no maintained release to move to. It is listed in `[advisories] ignore` until an `askama` release drops it. It reads `askama`'s own settings while the generator compiles.

### What is downloaded and verified

Every crate comes from crates.io, and each lockfile pins each crate to a version and a checksum that Cargo checks. No build script downloads anything. `make check-deps` checks the root workspace's graph, the fuzz package's and the generator's for advisories, licences, duplicate versions and sources.

### Why not write the bindings by hand

Without UniFFI, each platform's calls would be written by hand: JNI functions for Kotlin, a C interface and Swift wrappers for iOS, and the Rust on the other side of each, every one of them `unsafe`, with the conversions of every type and the polling of every future written twice and kept in step with the client by hand. UniFFI generates both sides from the Rust types. Its own `unsafe` is in `uniffi_core` and in the code its macros write into the crate that uses them. It is what the phone's client was planned around ([decision 21](decisions-and-tradeoffs.md#21-the-phones-core-reads-bytes-from-the-platforms-connection-and-sends-each-screen-its-changes)).

## The Android app's Gradle build

The app under `apps/android/` is built with Gradle, which brings its own set of dependencies. They are reviewed here as [decision 9](decisions-and-tradeoffs.md#9-mobile-dependencies-and-builds) asks, and checked by `make check-android` and `make check-android-deps`.

### What ships in the release app

The release app's runtime classpath is about a hundred libraries, all of them under Apache-2.0 (`net.java.dev.jna:jna` is also under LGPL-2.1-or-later, and this project takes the Apache-2.0 offer). The licence of each is listed in `apps/android/licences.txt`, and `contrib/check-android-deps.py` fails when a shipped library is missing from it, listed but not shipped, or under a licence outside its allowed list.

| Library | Why |
|---|---|
| `net.java.dev.jna:jna` 5.19.1 (an AAR with its own native `libjnidispatch.so`) | the code UniFFI generates calls the Rust library through it |
| `org.jetbrains.kotlinx:kotlinx-coroutines-core` 1.11.0, its `-jvm` artifact and its BOM | the code UniFFI generates runs its futures on it |
| `org.jetbrains.kotlin:kotlin-stdlib` 2.5.0 and `org.jetbrains:annotations` 23.0.0 | the Kotlin standard library, which the two above need |
| `androidx.compose` libraries (the bill of materials 2026.12.00: runtime, ui, foundation, animation, material3) and `androidx.activity:activity-compose` 1.13.0 | the screens are drawn with Jetpack Compose and Material 3 ([decision 1](decisions-and-tradeoffs.md#1-native-screens-on-each-platform-over-a-shared-rust-core)) |
| the AndroidX libraries those bring (`core`, `lifecycle`, `savedstate`, `collection`, `window`, `startup`, `profileinstaller` and others), `org.jspecify:jspecify`, `com.google.guava:listenablefuture` and `kotlinx-serialization` | each is a dependency of the Compose or Activity libraries above and is listed with its licence in `licences.txt` |

The app has no navigation library, image loader or state framework: the model is a `StateFlow` the screen reads. The Compose libraries need `compileSdk` 37.1, which the compile alone uses: the app still targets Android 15, so how Android treats it at runtime is unchanged. `:session` stays at 35.

### What the build downloads and verifies

Gradle, the Android Gradle plugin, Android's lint and test tools, and the Kotlin compiler are downloaded by the build. The Gradle distribution is pinned by version and by the SHA-256 of its zip in `gradle-wrapper.properties`, and the wrapper's jar is the one Gradle publishes for that release, with the SHA-256 `621008afc4f5d59357fcf06ffa644dd5aade5e091bdc363742710445f73cdaf8`. Every other artifact is pinned by `gradle/verification-metadata.xml`, which holds a SHA-256 for each, and the dependencies of each configuration of the application are locked in `app/gradle.lockfile`, which holds every library the modules it depends on ship; the other modules' own configurations are pinned by the catalog's versions and the checksums, and are not locked, so the Kotlin plugin's own tool libraries that only `:core` resolves are not scanned for advisories. None of them ships. A build that resolves a library the lock does not list fails, and a version a build file declares gives way to the locked one until the lock is written again with `./gradlew :app:dependencies --write-locks`. Write `gradle/verification-metadata.xml` again with an empty `GRADLE_USER_HOME`, since Gradle records only what it downloads and a cache from another build leaves artifacts a runner will fetch unrecorded. The Android SDK platform, build tools and NDK 27.1 come from the SDK manager, which asks for the licences to be accepted; nothing pins their contents beyond the version.

The Rust half is `contrib/android-rust.py`, which runs `cargo` with `--locked`, so it downloads the crates `Cargo.lock` and `uniffi-bindgen/Cargo.lock` name from crates.io, each checked against the checksum there, and runs UniFFI's generator with Cargo offline. No other Gradle build step downloads anything of its own.

### What is checked, and what is not

- `make check-android-deps` runs OSV-Scanner, a release pinned in the script and checked against its published checksum, over the libraries the release app ships and then over the whole lockfile, and fails on any advisory in either. The lockfile holds the Android Gradle plugin's own tools, whose versions the plugin chooses. Where its choice has an advisory (Bouncy Castle, Guava, commons-lang3 and httpclient have), the root `build.gradle.kts` pins the first fixed version for lint's tool configuration, and the line is removed when the plugin's own choice is past it.
- No check reads the licences of the build tools, which are not shipped.
- The debug build is signed with the key the release build uses, which is committed (`apps/android/app/shared.keystore`) and protects nothing. It signs every build until the app is distributed, and a host must refuse an app signed with it before then ([item 8](implementation-plan.md#8-give-the-phone-its-keys-at-pairing-and-check-the-phone-is-genuine)).

