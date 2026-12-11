import { StringDecoder } from 'node:string_decoder'
import { ProtocolError } from './errors.js'
import type { BravebotEvent, KnownEvent, KnownEventKind, Message, RunResult } from './types.js'

/**
 * Whether `event` is the known event named `kind`, and narrows it to that event's type. Checking
 * `event.event` alone does not narrow, since an event of a kind this version does not know also has
 * a string name. An unknown event is still passed on whole, and this guard is false for it.
 */
export function isEvent<K extends KnownEventKind>(event: BravebotEvent, kind: K): event is Extract<KnownEvent, { event: K }> {
  return event.event === kind
}

/**
 * Splits bytes into lines at `\n` only, keeping a character that arrives in two chunks whole.
 *
 * Nothing but `\n` ends a line, because the strings in a line are escaped and a separator that is
 * allowed inside one (such as U+2028) must not split it.
 */
export class LineSplitter {
  private readonly decoder = new StringDecoder('utf8')
  private rest = ''

  push(chunk: Buffer): string[] {
    this.rest += this.decoder.write(chunk)
    const parts = this.rest.split('\n')
    this.rest = parts.pop() ?? ''
    return parts
  }

  /** The unfinished line left when the stream ended, if there is one. */
  end(): string[] {
    this.rest += this.decoder.end()
    const last = this.rest
    this.rest = ''
    return last === '' ? [] : [last]
  }
}

/**
 * Reads one line of stdout. Every line is one JSON object (SDK-5), so an empty or blank line is
 * not the stream and is a `ProtocolError` like any other line that is not JSON.
 *
 * An object with an `event` field is an event and one without is the result object (CLI-24). The
 * library reads only the envelope: `event`, and `ok` and `status` of the result. Everything else is
 * carried as it was written.
 */
export function parseLine(line: string, number: number): Message {
  const text = line.endsWith('\r') ? line.slice(0, -1) : line
  let value: unknown
  try {
    value = JSON.parse(text)
  } catch {
    throw new ProtocolError(`line ${number} of the output is not JSON`)
  }
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    throw new ProtocolError(`line ${number} of the output is not an object`)
  }
  const object = value as Record<string, unknown>
  if ('event' in object) {
    if (typeof object.event !== 'string') throw new ProtocolError(`line ${number} of the output has an event that is not a name`)
    return { type: 'event', event: object as unknown as BravebotEvent }
  }
  if (typeof object.ok !== 'boolean' || typeof object.status !== 'number') {
    throw new ProtocolError(`line ${number} of the output is neither an event nor a result`)
  }
  return { type: 'result', result: object as unknown as RunResult }
}
