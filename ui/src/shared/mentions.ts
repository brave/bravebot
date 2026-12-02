/**
 * Naming a project file with `@` in the composer (NAME-9).
 *
 * The rules live in the `bravebot-mentions` crate, which the terminal calls directly and the
 * window reaches through the bridge's `mentions.offer`, `mentions.take` and `mentions.named`. What
 * is left here is the shape of each request and answer. The window writes nothing into a draft
 * itself: it sends the draft, the caret and the pick, and applies the draft and caret that come back.
 */

/** One thing in the project a mention could name. */
export interface MentionEntry {
  /** Project-relative, with a trailing slash for a directory so it reads as one. */
  path: string
  /** `path` drawn so a character that reads as whitespace or as nothing is visible (NAME-4). From the bridge. */
  shownPath: string
  /** The path as it is written in a line: each whitespace character and backslash behind a backslash (NAME-8). From the bridge. */
  written: string
  directory: boolean
  /** Which kind of thing the row names. A `definition` row is addressed for one turn and never written as an `@` name (ADDRESS-2). From the bridge. */
  kind: 'file' | 'directory' | 'session' | 'definition'
  /** A definition row's description, else `null`. From the bridge. */
  description: string | null
  /** A definition row's marker, the `[@name]` a pick writes into the draft, built by `bravebot_mentions::marker` as the terminal's is; else `null`. From the bridge. */
  marker: string | null
}

/** The bridge's answer to `mentions.offer` for the text before the caret and one cursor row. */
export interface MentionOffer {
  /** What follows the `@` of the last word while it is being typed, else `null`. */
  typed: string | null
  /** The last word of the text the offer was asked for, which a completion replaces. From the bridge, as the terminal's is. */
  word: string | null
  entries: MentionEntry[]
  /** NAME-7: whether Enter on the cursor's row completes the name rather than sending the line. */
  completes: boolean
}

/** The bridge's answer to `mentions.offer`, or nothing offered when it is out of shape. Each row is kept as the bridge sent it, its `kind` and `description` with it. */
export function offerOf(answer: Partial<MentionOffer> | undefined): MentionOffer {
  return typeof answer?.typed === 'string' && Array.isArray(answer.entries)
    ? { typed: answer.typed, word: typeof answer.word === 'string' ? answer.word : null, entries: answer.entries, completes: answer.completes === true }
    : { typed: null, word: null, entries: [], completes: false }
}

/**
 * The definition a row addresses when it is picked, with the marker the bridge built for it, or
 * `null` for a row that is written as an `@` name (ADDRESS-2). A definition row with no marker is
 * out of shape and picks nothing, so the window never makes a marker of its own.
 */
export function definitionOf(entry: MentionEntry): { name: string; description: string | null; marker: string } | null {
  return entry.kind === 'definition' && typeof entry.marker === 'string'
    ? { name: entry.path, description: entry.description ?? null, marker: entry.marker }
    : null
}

/** The bridge's answer to `mentions.take`: the whole new draft and where the caret goes in it, in UTF-16 units. */
export interface Taken {
  draft: string
  caret: number
}

/** What a person picked, as `mentions.take` is told it. The bridge writes it into the draft. */
export type MentionPick =
  | { kind: 'reference'; path: string; directory: boolean }
  | { kind: 'definition'; marker: string; earlier: string | null }

/** The pick of a file, directory or session row: its path as the offer listed it, not as it is written. */
export function referencePick(entry: MentionEntry): MentionPick {
  return { kind: 'reference', path: entry.path, directory: entry.directory }
}

/** The pick of a definition or a bot, by the `marker` written for it, and the `earlier` pick's marker to take out of the draft. */
export function markerPick(marker: string, earlier: string | null): MentionPick {
  return { kind: 'definition', marker, earlier }
}

/** The bridge's answer to `mentions.take`, or `null` where it took nothing or answered out of shape. */
export function takenOf(answer: unknown): Taken | null {
  if (typeof answer !== 'object' || answer === null) return null
  const { draft, caret } = answer as Partial<Taken>
  if (typeof draft !== 'string' || typeof caret !== 'number' || !Number.isInteger(caret) || caret < 0 || caret > draft.length) return null
  return { draft, caret }
}

/** The answer to a take asked for the draft `sent`, kept only while the draft is still `now`. */
export function takenIfCurrent(sent: string, now: string, answer: unknown): Taken | null {
  return sent === now ? takenOf(answer) : null
}
