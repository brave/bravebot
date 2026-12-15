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
 * name (SESSION-19), so Undo is not offered. A turn the window still draws as running may have
 * listed its points before the name was written, whether the answer was `afterTurn` or `now`,
 * since a turn lets go of the chat before its end reaches the window, so that turn's end offers
 * none either. The name is the person's, so the first prompt does not replace it.
 */
export function renamedLive(old: Live, answer: RenamedSession): Live {
  return {
    ...old,
    rewind: [],
    named: true,
    renamedInTurn: old.running ? true : old.renamedInTurn,
    summary: { ...old.summary, title: answer.title },
  }
}

/** What renaming reaches in the window: its open chats, the bridge and the chats' state. */
export interface Renamer {
  opened: () => Iterable<Live>
  byHandle: (handle: string) => Live | undefined
  call: (params: Record<string, string>) => Promise<RenamedSession>
  updateSession: (handle: string, update: (old: Live | null) => Live | null) => void
}

/**
 * Rename a conversation, and the open chat with it. Throws the bridge's refusal, or that the chat
 * the dialog was opened on is no longer open and has no id to be renamed by.
 */
export async function rename(renaming: Renaming, name: string, through: Renamer): Promise<RenamedSession> {
  const open = openFor(renaming, through.opened(), through.byHandle)
  const params = renameParams(renaming, open, name)
  if (!params) throw new Error('That chat is no longer open.')
  const answer = await through.call(params)
  if (open) through.updateSession(open.handle, (old) => (old ? renamedLive(old, answer) : old))
  return answer
}
