// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

plugins {
    alias(libs.plugins.kotlin.jvm)
}

// The part of the app that is plain Kotlin: interfaces and logic that call no Android API. This is
// a module for the JVM, so the Android classes are not on its classpath and an `android.` import
// here fails to compile. The modules that do call Android implement these interfaces and are given
// to the code that uses them; nothing here reaches back to them.
kotlin {
    jvmToolchain(21)
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

dependencies {
    // The pairing waits for the host's answer without holding a thread.
    implementation(libs.coroutines)
    testImplementation(libs.junit)
}
