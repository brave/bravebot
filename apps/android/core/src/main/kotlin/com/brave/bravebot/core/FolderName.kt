// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/**
 * What a session's project is called on screen: the folder's own name, as the person knows it, and
 * the whole path only for a folder with no last part, such as the root, so a session is never
 * labelled with nothing.
 */
fun folderName(folder: String): String = folder.trimEnd('/').substringAfterLast('/').ifEmpty { folder }
