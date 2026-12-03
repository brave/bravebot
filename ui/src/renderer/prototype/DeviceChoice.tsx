// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

import { useId } from 'react'
import { Checkbox, Icon } from '../nala'

/**
 * The paired devices watching a session, drawn beside a question a yes to which would stop them
 * (decision 18), each with a box that lets it go on seeing the session the yes widens. Every box
 * starts unticked, so a yes lets no device through that the person did not tick.
 *
 * `devices` is every device shown for this question, and `watching` those the host says watch now:
 * one that stopped watching keeps its row, unticked and disabled, so the answers below do not move
 * under the pointer. The group is a row the yes waits on having been seen (`data-deciding`).
 */
export function DeviceChoice({ devices, watching, chosen, onChange, disabled }: {
  devices: readonly string[]
  watching: readonly string[]
  chosen: ReadonlySet<string>
  onChange: (device: string, on: boolean) => void
  disabled: boolean
}): React.JSX.Element | null {
  const head = useId()
  if (devices.length === 0) return null
  return (
    <div className="device-choice" role="group" aria-labelledby={head} data-deciding="all" data-test="device-choice">
      <p className="device-choice-head" id={head}>
        <Icon name="smartphone" />
        <span>A yes stops the phones watching this session. Tick a phone to let it keep watching.</span>
      </p>
      <ul className="device-choice-list">
        {devices.map((device) => {
          const gone = !watching.includes(device)
          const off = disabled || gone
          return (
          <li key={device}>
            <Checkbox
              checked={!gone && chosen.has(device)}
              isDisabled={off}
              size="small"
              onChange={({ checked }) => onChange(device, checked)}
              data-test="device-let-through"
              data-device={device}
              // The box's state as a test reads it, which a page drawn outside a browser has no other way to show.
              data-ticked={!gone && chosen.has(device) ? 'true' : 'false'}
              data-disabled={off ? 'true' : 'false'}
            >
              {gone ? `${device} is no longer watching` : `Let ${device} keep watching`}
            </Checkbox>
          </li>
          )
        })}
      </ul>
    </div>
  )
}

/** The devices among `devices` that were ticked, in the order the host gave them. */
export function ticked(devices: readonly string[], chosen: ReadonlySet<string>): string[] {
  return devices.filter((device) => chosen.has(device))
}

/** `shown` with each of `watching` it does not yet hold added at the end, so a row once drawn stays. */
export function shownWith(shown: readonly string[], watching: readonly string[]): readonly string[] {
  const added = watching.filter((device) => !shown.includes(device))
  return added.length === 0 ? shown : [...shown, ...added]
}

/** The phones ticked for one question, so a tick never carries over to the next. */
export type Ticks = { question: number | 'trust'; devices: ReadonlySet<string> }

/** The phones ticked for `question`: none when the ticks were for another question. */
export function ticksFor(ticks: Ticks, question: number | 'trust'): ReadonlySet<string> {
  return ticks.question === question ? ticks.devices : new Set()
}

/** `ticks` with `device` ticked or not for `question`, starting from none when `question` is new. */
export function withTick(ticks: Ticks, question: number | 'trust', device: string, on: boolean): Ticks {
  return { question, devices: withDevice(ticksFor(ticks, question), device, on) }
}

/**
 * `ticks` without each phone that is no longer watching, so a phone that leaves and comes back, or
 * another device paired under its name, starts unticked. `ticks` itself when every ticked phone
 * still watches.
 */
export function keptWatching(ticks: Ticks, watching: readonly string[]): Ticks {
  const left = [...ticks.devices].filter((device) => !watching.includes(device))
  if (left.length === 0) return ticks
  return { question: ticks.question, devices: new Set([...ticks.devices].filter((device) => watching.includes(device))) }
}

/** The phones an answer names: the ticked ones still watching for a yes, and none for a no. */
export function namedBy(approve: boolean, watching: readonly string[], chosen: ReadonlySet<string>): string[] {
  return approve ? ticked(watching, chosen) : []
}

/** `chosen` with `device` ticked or not. */
export function withDevice(chosen: ReadonlySet<string>, device: string, on: boolean): ReadonlySet<string> {
  const next = new Set(chosen)
  if (on) next.add(device)
  else next.delete(device)
  return next
}
