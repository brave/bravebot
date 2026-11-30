// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

import { ProtocolError } from './errors.js'

/**
 * The names `session.devices` gives of the paired devices watching a session. Anything but a list of
 * names is a protocol fault.
 */
export function decodeDevices(value: unknown, where: string): string[] {
  if (!Array.isArray(value) || !value.every((name) => typeof name === 'string')) {
    throw new ProtocolError(`${where}.devices must be a list of names`)
  }
  return [...value]
}
