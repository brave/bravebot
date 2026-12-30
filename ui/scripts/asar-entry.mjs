// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// Whether an application archive (`app.asar`) holds a file, and how big it is, read from the
// archive's own header with Node's own modules. The header is a size-prefixed block holding a JSON
// tree of the archive's files; the bytes of the files follow it.
import { closeSync, openSync, readSync } from 'node:fs'

function readAt(descriptor, length, position) {
  const buffer = Buffer.alloc(length)
  const read = readSync(descriptor, buffer, 0, length, position)
  if (read !== length) throw new Error(`the archive ends ${length - read} bytes short`)
  return buffer
}

/**
 * The size of `inner` (a path with `/`) in the archive at `archive`, or null where the archive has
 * no such file. Throws where the file is not an archive.
 */
export function asarEntrySize(archive, inner) {
  const descriptor = openSync(archive, 'r')
  try {
    const sizes = readAt(descriptor, 8, 0)
    const headerSize = sizes.readUInt32LE(4)
    const header = readAt(descriptor, headerSize, 8)
    const length = header.readUInt32LE(4)
    let node = JSON.parse(header.toString('utf8', 8, 8 + length))
    for (const part of inner.split('/')) {
      node = node.files?.[part]
      if (node === undefined) return null
    }
    return typeof node.size === 'number' ? node.size : null
  } finally {
    closeSync(descriptor)
  }
}
