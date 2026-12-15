// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

import com.android.build.api.variant.HostTestBuilder
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.library)
}

// The Rust half of the build is contrib/android-rust.py, which this runs once for each thing the
// app needs from the workspace, so Gradle holds no Rust logic of its own. Everything it writes is
// under this module's build directory, and nothing it writes is committed.
val rustScript = rootDir.resolve("../../contrib/android-rust.py")

// The ABIs the app is built for: a phone, and an emulator on an x86 machine. An emulator on an
// ARM machine runs the first.
val androidAbis = listOf("arm64-v8a", "x86_64")

abstract class RustLibraries : DefaultTask() {
    @get:Inject
    abstract val exec: ExecOperations

    @get:Input
    abstract val script: Property<String>

    @get:Input
    abstract val profile: Property<String>

    @get:Input
    abstract val abis: ListProperty<String>

    @get:OutputDirectory
    abstract val output: DirectoryProperty

    init {
        outputs.upToDateWhen { false }
    }

    @TaskAction
    fun run() {
        for (abi in abis.get()) {
            exec.exec {
                commandLine(
                    "python3", script.get(), "library", "--abi", abi, "--build-type", profile.get(),
                    "--out", output.get().asFile.path
                )
            }
        }
    }
}

abstract class RustStep : DefaultTask() {
    @get:Inject
    abstract val exec: ExecOperations

    @get:Input
    abstract val script: Property<String>

    @get:Input
    abstract val arguments: ListProperty<String>

    @get:OutputDirectory
    abstract val output: DirectoryProperty

    init {
        // Cargo decides what is out of date, and it is quick when nothing is.
        outputs.upToDateWhen { false }
    }

    @TaskAction
    fun run() {
        exec.exec {
            commandLine(
                listOf("python3", script.get()) + arguments.get() + listOf("--out", output.get().asFile.path)
            )
        }
    }
}

val phoneResources = tasks.register<RustStep>("generatePhoneResources") {
    description = "Writes the phone's words as Android string resources from the catalogs."
    script = rustScript.path
    arguments = listOf("resources")
    output = layout.buildDirectory.dir("generated/rust/res")
}

val phoneMessages = tasks.register<RustStep>("generatePhoneMessages") {
    description = "Writes the Kotlin that names the resource of each phone message."
    script = rustScript.path
    arguments = listOf("messages")
    output = layout.buildDirectory.dir("generated/rust/messages")
}

android {
    namespace = "com.brave.bravebot.session"
    compileSdk = 35
    ndkVersion = "27.1.12297006"

    defaultConfig {
        minSdk = 31
    }

    // The same Java level as :core, so code is shared across the modules without a mismatch.
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    lint {
        abortOnError = true
        warningsAsErrors = true
        checkAllWarnings = false
        lintConfig = file("lint.xml")
    }
}

dependencies {
    implementation(libs.jna) { artifact { type = "aar" } }
    implementation(libs.coroutines)
    testImplementation(libs.junit)
}

androidComponents {
    // The release build's own tests run too.
    beforeVariants(selector().withBuildType("release")) { variant ->
        variant.hostTests[HostTestBuilder.UNIT_TEST_TYPE]?.enable = true
    }
    onVariants { variant ->
        // A build type that is neither would get a library with or without the replay transport by
        // a guess, so a new one has to be named here, with its profile.
        val rustProfile = when (variant.buildType) {
            "debug" -> "debug"
            "release" -> "release"
            else -> error("the build type ${variant.buildType} has no Rust profile: name one in session/build.gradle.kts")
        }
        val variantName = variant.name.replaceFirstChar { it.uppercase() }
        // Each variant's Kotlin is written from a host build with the features of the library it
        // ships, so a debug app can call what only a debug library exports and a release app's
        // Kotlin names nothing its library lacks.
        val kotlinBindings = tasks.register<RustStep>("generate${variantName}Bindings") {
            description = "Generates the Kotlin the session client is called through."
            script = rustScript.path
            arguments = listOf("bindings", "--build-type", rustProfile)
            output = layout.buildDirectory.dir("generated/rust/bindings/${variant.name}")
        }
        variant.sources.kotlin?.addGeneratedSourceDirectory(kotlinBindings, RustStep::output)
        variant.sources.res?.addGeneratedSourceDirectory(phoneResources, RustStep::output)
        variant.sources.kotlin?.addGeneratedSourceDirectory(phoneMessages, RustStep::output)
        val libraries = tasks.register<RustLibraries>("build${variantName}Libraries") {
            description = "Builds the session client for each ABI, with the replay transport in a debug build."
            script = rustScript.path
            profile = rustProfile
            abis = androidAbis
            output = layout.buildDirectory.dir("generated/rust/jni/${variant.name}")
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(libraries, RustLibraries::output)
    }
}
