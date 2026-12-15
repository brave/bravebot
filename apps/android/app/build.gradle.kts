// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

import com.android.build.api.variant.HostTestBuilder

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "com.brave.bravebot"
    // The API the code compiles against, which the Compose libraries' own requirement sets. The app
    // still targets Android 15, so how Android treats it at runtime is unchanged.
    compileSdk {
        version = release(37) {
            minorApiLevel = 1
        }
    }
    // The NDK that strips the native libraries :session builds. The module that packages them is the
    // one that strips them, so this matches :session's.
    ndkVersion = "27.1.12297006"

    defaultConfig {
        applicationId = "com.brave.bravebot"
        minSdk = 31
        targetSdk = 35
        versionCode = 1
        versionName = "0.0.0"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    // One test key, kept in the repository, signs every build until the app is distributed, so
    // every developer and every agent installs over the last build. It is not a secret and it
    // protects nothing.
    signingConfigs {
        create("shared") {
            storeFile = file("shared.keystore")
            storePassword = "android"
            keyAlias = "bravebot"
            keyPassword = "android"
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
            signingConfig = signingConfigs.getByName("shared")
        }
        release {
            signingConfig = signingConfigs.getByName("shared")
        }
    }

    // The same Java level as :core, so code is shared across the modules without a mismatch.
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        buildConfig = true
    }

    lint {
        abortOnError = true
        warningsAsErrors = true
        checkAllWarnings = false
        lintConfig = file("lint.xml")
    }
}

dependencies {
    implementation(project(":core"))
    implementation(project(":session"))
    implementation(project(":ui"))
    implementation(platform(libs.compose.bom))
    implementation(libs.activity.compose)
    implementation(libs.coroutines)
    testImplementation(libs.junit)
}

// Each configuration of the application resolves to the versions in gradle.lockfile, which the
// dependency check reads and a change to a dependency updates on purpose:
// `./gradlew :app:dependencies --write-locks`. The application's release runtime classpath holds
// every library the modules it depends on ship, and the lint tool's libraries are the same in the
// two Android modules, so this one file is what the scanners and the licence list read. The other
// modules' own configurations are pinned by the versions in the catalog and by the checksums, and
// are not locked. That leaves the Kotlin plugin's own tool libraries, which only :core resolves
// (the ABI validator, the commonizer), pinned by checksum and not scanned for advisories; they
// never ship.
dependencyLocking {
    lockAllConfigurations()
}

androidComponents {
    // The release build's own tests run too. They cover the policy that decides whether the window
    // is secure; that the activity applies it is checked on a device by check-android-device.
    beforeVariants(selector().withBuildType("release")) { variant ->
        variant.hostTests[HostTestBuilder.UNIT_TEST_TYPE]?.enable = true
    }
}
