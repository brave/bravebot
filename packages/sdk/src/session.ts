import { start } from './process.js'
import { SessionCore } from './session-impl.js'
import type { SessionOptions } from './types.js'

/**
 * One `bravebot --json-stream --input-format lines` process and the conversation it carries
 * (CLI-36). Turns run one after another over one session record.
 *
 * The constructor takes the caller's options only: the process is always started by the library
 * with the command line it builds from them. Use `startSession` to make one.
 */
export class Session extends SessionCore {
  constructor(options: SessionOptions = {}) {
    super(options, start)
  }
}

/** Starts a session. Throws an `ArgumentError`, and starts nothing, for an option the library does not offer. */
export function startSession(options: SessionOptions = {}): Session {
  return new Session(options)
}
