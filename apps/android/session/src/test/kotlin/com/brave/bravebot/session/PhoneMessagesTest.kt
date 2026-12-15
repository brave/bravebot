// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PhoneMessagesTest {
    /** A message that is a string is looked up as one, by the id the presenter gives. */
    @Test
    fun a_string_message_is_found_by_its_id() {
        assertEquals(
            PhoneResource.Text(R.string.phone_control_send),
            PhoneMessages.resource("phone-control-send"),
        )
    }

    /** A message that counts is looked up as a plural, so the app chooses its form by the count. */
    @Test
    fun a_message_that_counts_is_found_as_a_plural() {
        assertEquals(
            PhoneResource.Plural(R.plurals.phone_chat_omitted),
            PhoneMessages.resource("phone-chat-omitted"),
        )
    }

    /** An id the phone does not have is not found, so the app does not draw a guess. */
    @Test
    fun an_id_the_phone_does_not_have_is_not_found() {
        assertNull(PhoneMessages.resource("phone-no-such-message"))
    }
}
