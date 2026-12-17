/**
 * `/watch` typed into the composer (CMD-1, FSWATCH-13). The bridge reads the argument with the
 * terminal's own parser, lists, stops or arms the watch, and answers with the lines to draw
 * (crates/ui-bridge/src/watch_command.rs). The window sends the line and draws the answer.
 */

/** What `watch.command` answers. */
export interface WatchAnswer {
  /** Each line already has its control characters pictured by the bridge. */
  lines: string[]
  /** The commands the lines name, in the order they stand, drawn as code. */
  codes: string[]
  /** True when the command ended in a refusal, as the bridge reported its outcome; it is not worked out from the text of a line. */
  refused: boolean
  /** The number of the watch the line armed, or null for an answer that armed none. */
  number: number | null
}

/**
 * The argument of a line that is `/watch` or `/watch <text>`, or null for any other line.
 *
 * Applied only to the text a person typed into the composer (CMD-1). A longer word such as
 * `/watches` is a prompt (CMD-2). `/watch` alone gives an empty argument, which the bridge answers
 * with a list of the watches.
 */
export function watchArgument(line: string): string | null {
  const rest = line.trim()
  if (rest === '/watch') return ''
  if (!rest.startsWith('/watch ')) return null
  return rest.slice('/watch '.length).trim()
}
