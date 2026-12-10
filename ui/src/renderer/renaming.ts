import type { RenamedSession } from '../shared/protocol'
import type { Live } from './live'

/** A conversation to rename: a row's summary, or the open chat named by its handle. */
export type Renaming = { id: string | null; directory: string; title: string; handle?: string }

/**
 * The chat the window has open that a rename is for, if it has one. One named by its handle is
 * that chat whatever id it has since been given; otherwise the row's id and folder find it.
 */
export function openFor(renaming: Renaming, opened: Iterable<Live>, byHandle: (handle: string) => Live | undefined): Live | undefined {
  if (renaming.handle !== undefined) return byHandle(renaming.handle)
  if (renaming.id === null) return undefined
  return [...opened].find((item) => (item.summary.id ?? item.draftId) === renaming.id && item.summary.directory === renaming.directory)
}

/**
 * What `session.rename` is sent: an open chat by its handle, so a rename during a turn is written
 * when the turn saves, and a stored one by folder and id. `null` when the chat was open and is no
 * longer, which leaves nothing to name it by.
 */
export function renameParams(renaming: Renaming, open: Live | undefined, name: string): Record<string, string> | null {
  if (open) return { session: open.handle, name }
  if (renaming.id === null) return null
  return { directory: renaming.directory, id: renaming.id, name }
}

/**
 * An open chat once the bridge has renamed it. The bridge gives up the rewind points with the old
 * name (SESSION-19), so Undo is not offered, and a turn still running when the rename was
 * answered lists points at its end that the name has since given up. The name is the person's,
 * so the first prompt does not replace it.
 */
export function renamedLive(old: Live, answer: RenamedSession): Live {
  return {
    ...old,
    rewind: [],
    named: true,
    renamedInTurn: old.running && answer.renamed === 'afterTurn' ? true : old.renamedInTurn,
    summary: { ...old.summary, title: answer.title },
  }
}
