// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/**
 * The language the person set on the phone, as a BCP 47 tag such as `fr-CA`. The screens pass it
 * to the bindings, which say each state's words in the catalog that best answers it, so no screen
 * looks up a string or forms a plural. The application implements it with the device's setting.
 */
fun interface Language {
    fun tag(): String
}
