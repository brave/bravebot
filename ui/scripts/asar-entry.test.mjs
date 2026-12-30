// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

import assert from 'node:assert/strict'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { asarEntrySize } from './asar-entry.mjs'

/** An archive in the format the packager writes: the size words, the JSON header, then the files. */
function archive(files) {
  const json = Buffer.from(JSON.stringify({ files }))
  const padded = Math.ceil(json.length / 4) * 4
  const header = Buffer.alloc(8 + padded)
  header.writeUInt32LE(4 + padded, 0)
  header.writeUInt32LE(json.length, 4)
  json.copy(header, 8)
  const sizes = Buffer.alloc(8)
  sizes.writeUInt32LE(4, 0)
  sizes.writeUInt32LE(header.length, 4)
  const path = join(mkdtempSync(join(tmpdir(), 'asar-')), 'app.asar')
  writeFileSync(path, Buffer.concat([sizes, header, Buffer.alloc(16)]))
  return path
}

const tree = { out: { files: { main: { files: { 'module.wasm': { size: 12, offset: '0' }, empty: { files: {} } } } } } }

test('the size of a file in the archive is read from its header', () => {
  assert.equal(asarEntrySize(archive(tree), 'out/main/module.wasm'), 12)
})

test('a file the archive does not hold, and a directory, have no size', () => {
  const path = archive(tree)
  assert.equal(asarEntrySize(path, 'out/main/other.wasm'), null)
  assert.equal(asarEntrySize(path, 'out/renderer/module.wasm'), null)
  assert.equal(asarEntrySize(path, 'out/main'), null)
})

test('a file that is not an archive is an error', () => {
  const path = join(mkdtempSync(join(tmpdir(), 'asar-')), 'not.asar')
  writeFileSync(path, 'short')
  assert.throws(() => asarEntrySize(path, 'out/main/module.wasm'))
})
