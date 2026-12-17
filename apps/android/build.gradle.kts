// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.jvm) apply false
    alias(libs.plugins.kotlin.compose) apply false
}

subprojects {
    // Android's lint tool runs on libraries the Android Gradle plugin chooses, and the versions it
    // chooses have advisories. They run on a developer's machine and in CI, never in the app. The
    // first fixed versions are in gradle/libs.versions.toml; remove each line when the plugin's own
    // choice is at or past it.
    configurations.configureEach {
        if (name == "androidLintTool") {
            resolutionStrategy.eachDependency {
                when ("${requested.group}:${requested.name}") {
                    "org.bouncycastle:bcprov-jdk18on", "org.bouncycastle:bcpkix-jdk18on" -> useVersion(libs.versions.lint.bouncycastle.get())
                    "com.google.guava:guava" -> useVersion(libs.versions.lint.guava.get())
                    "org.apache.commons:commons-lang3" -> useVersion(libs.versions.lint.commons.lang3.get())
                    "org.apache.httpcomponents:httpclient" -> useVersion(libs.versions.lint.httpclient.get())
                }
            }
        }
    }
}
