# Mobile app dependencies

The review [decision 9](decisions-and-tradeoffs.md#9-mobile-dependencies-and-builds) requires for the phone apps.

No phone app is in the tree, so there is nothing to review yet. The phone's Rust client records the review of UniFFI and the crates its bindings pull in when it lands, and each native app records its own when it lands: its direct and transitive additions, their licences, their install and build scripts and native code, what an install and a build download, and what is and is not verified. That covers UniFFI and the Rust crates its bindings pull in, the Gradle and Swift Package Manager dependencies, and the Rust targets for Android and iOS. The Gradle build carries dependency verification metadata, and anything an iOS build downloads has a pinned checksum.
