/**
 * Naming a project file with `@` in the composer (NAME-9).
 *
 * The rules live in the `bravebot-mentions` crate, which the terminal calls directly and the
 * window reaches through the bridge's `mentions.offer` and `mentions.named`. What is left here is
 * the shape of the answer and the one edit the composer makes to its own draft.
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

/** A draft and where the caret goes in it. */
export interface Written {
  draft: string
  caret: number
}

/**
 * The text before the caret with its last `word` replaced by `written`, and the text after the
 * caret kept as it was. The caret is the browser's `selectionStart`, which counts UTF-16 units as
 * the draft's own indices do.
 *
 * Where nothing follows, a finished word gets the space that closes it and a directory (not
 * `finished`) gets none, so the path goes on. Where text follows, a space keeps the word from
 * running into it, the one already there where there is one. The caret goes after that space for a
 * finished word and directly after a directory's slash. These are the terminal's rules
 * (`Session::write_reference_word`).
 */
export function writeReferenceWord(written: string, tail: string, finished: boolean): Written {
  if (tail.length === 0) {
    const draft = finished ? `${written} ` : written
    return { draft, caret: draft.length }
  }
  // A character that reads as whitespace is one UTF-16 unit, so the caret steps over it as one.
  const gap = /^\s/u.test(tail) ? '' : ' '
  const caret = !finished ? written.length : gap === '' ? written.length + 1 : written.length + gap.length
  return { draft: `${written}${gap}${tail}`, caret }
}

/**
 * The draft with the `word` before the caret replaced by the chosen entry. The text after the
 * caret is kept, a file gets the space that closes it, and a directory does not, so typing
 * continues into it. The word and the way the name is written are the bridge's, so a name
 * holding a space is completed to the escaped text the terminal writes and not to a different
 * path.
 *
 * `null` where the text before the caret does not end in `word`, as when the offer was made for
 * another draft or another caret, so nothing is spliced at the wrong place.
 */
export function acceptMention(draft: string, caret: number, entry: MentionEntry, word: string | null): Written | null {
  const at = Math.max(0, Math.min(caret, draft.length))
  const head = draft.slice(0, at)
  if (word === null || !word.startsWith('@') || !head.endsWith(word)) return null
  return writeReferenceWord(`${head.slice(0, head.length - word.length)}@${entry.written}`, draft.slice(at), !entry.directory)
}
