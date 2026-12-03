// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A test can make the local host fail to keep the copy of a client's channel that `quit` ends
//! (HOST-1), which no test can cause by other means: it needs the system to refuse a `dup`.
//!
//! A build with the `test-hosts` feature reads one variable, and a build without the feature holds
//! no code that reads it. A release build with the feature does not compile (the refusal at the top
//! of this crate), so the variable is a setting of no build that ships. Its presence is the whole of
//! its value, and nothing that decides from a byte of a file, a reply or a page reads it.

/// The variable that makes the copy fail, in a build with the `test-hosts` feature.
#[cfg(all(feature = "test-hosts", debug_assertions))]
pub const FAIL_TO_KEEP_CHANNEL: &str = "BRAVEBOT_TEST_HOST_FAIL_TO_KEEP_CHANNEL";

/// Whether a test asked for the copy of a client's channel to fail: [`FAIL_TO_KEEP_CHANNEL`] is set.
/// Always false where the build has no such seam.
pub fn channel_copy_fails() -> bool {
    #[cfg(all(feature = "test-hosts", debug_assertions))]
    {
        std::env::var_os(FAIL_TO_KEEP_CHANNEL).is_some()
    }
    #[cfg(not(all(feature = "test-hosts", debug_assertions)))]
    {
        false
    }
}
