// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import uniffi.bravebot_session_bindings.Message

/**
 * The resource a message the presenter gives is written as, or null where the phone has none. The
 * presenter names the message by its id and the app holds no words of its own: the resources are
 * written from the catalogs, and [PhoneMessages] is written beside them, so a string that is missing
 * fails the build.
 */
fun resourceOf(message: Message): PhoneResource? = PhoneMessages.resource(message.id)
