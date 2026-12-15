// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.compose)
}

// The screens, drawn with Jetpack Compose and Material 3 from what the bindings give. A screen
// holds no words and fetches no string: it draws the pieces of text it is handed. Whatever needs an
// Android service is an interface in :core that :app implements, so this module calls none.

android {
    namespace = "com.brave.bravebot.ui"
    // The API the code compiles against, which the Compose libraries' own requirement sets. The app
    // still targets Android 15, so how Android treats it at runtime is unchanged.
    compileSdk {
        version = release(37) {
            minorApiLevel = 1
        }
    }

    defaultConfig {
        minSdk = 31
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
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
    implementation(project(":core"))
    implementation(project(":session"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.coroutines)
    testImplementation(libs.junit)
    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test)
    androidTestImplementation(libs.junit)
    androidTestImplementation(libs.compose.ui.test.manifest)
}

androidComponents {
    // The release build's own tests run too.
    beforeVariants(selector().withBuildType("release")) { variant ->
        variant.hostTests[com.android.build.api.variant.HostTestBuilder.UNIT_TEST_TYPE]?.enable = true
    }
}
