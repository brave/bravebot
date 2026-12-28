// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import org.junit.Assert.assertEquals
import org.junit.Test

class FolderNameTest {
    /** A session's project is named by its folder's own name, which the person knows, and not by the folder's path or an id. */
    @Test
    fun a_folder_is_named_by_its_last_part() {
        assertEquals("project", folderName("/Users/me/work/project"))
        assertEquals("project", folderName("/Users/me/work/project/"))
    }

    /** A folder with no last part is named by itself, so a session is never labelled with nothing. */
    @Test
    fun a_folder_with_no_last_part_is_named_by_itself() {
        assertEquals("/", folderName("/"))
    }
}
