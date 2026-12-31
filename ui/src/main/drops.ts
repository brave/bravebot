/**
 * Grants for files a person dropped on the window.
 *
 * A drop is the one gesture that may hand the agent a file outside the project (DROP-3), so where
 * its path comes from is the whole of its justification (DROP-1). The path is taken in the preload,
 * from a drop event the browser marked trusted, and comes straight here. The page is never told it.
 * What the page gets back is an opaque id bound to the session the file was dropped on, and a name
 * to show, the way the native picker's grants work in `files.ts`.
 *
 * What each file is, the word its marker uses, and whether it is too large to carry are asked of
 * the bridge (`drops.classify`), which answers from the rules the terminal stages a drop by and
 * builds the note for a file over the cap. This process checks the file and mints the grant; it
 * holds none of those rules, no cap and no wording of a size.
 *
 * At send the page names ids, never paths, and each id is checked again: the file is still there
 * and still a regular file. A grant that fails refuses the send with a message saying which file,
 * so the turn never starts without it (DROP-10). One that grew past the cap since is refused by the
 * bridge's `turn.send`, with the same note.
 */

import { randomUUID } from 'node:crypto'
import { lstatSync, realpathSync } from 'node:fs'
import { basename, isAbsolute, relative, sep } from 'node:path'
import type { DropKind, DropOutcome } from '../shared/drops'
import { rootForSession } from './files'

interface Grant {
  /** The dropped path resolved through any links, so a link moved later cannot redirect it. */
  path: string
  name: string
  kind: DropKind
}

/** A dropped path that is a regular file, before the bridge has said what it is. */
interface Found {
  path: string
  name: string
  /** The path resolved through any links. */
  real: string
  size: number
}

/**
 * What the bridge says a dropped file is: its kind and marker noun, the note to show for one too
 * large to carry, or `null` for a type nothing takes.
 */
export type Classified = { kind: DropKind; noun: string } | { note: string } | null

/** Asks the bridge's `drops.classify` about each file, answering in the same order. */
export type Classify = (files: { path: string; bytes: number }[]) => Promise<unknown>

const grants = new Map<string, Map<string, Grant>>()

/** More than anybody drags at once; a longer list is not a drop. */
const MOST_IN_ONE_DROP = 100

/** A send refused because of what it carried, in words the person can act on. */
export class SendRefused extends Error {}

/**
 * Grant each dropped path to `session`, in the order they were dropped.
 *
 * Only a session this process confirmed (one with a root in `files.ts`) can hold a grant, so a drop
 * cannot outlive or precede the session it was meant for. A bridge that cannot say what the files
 * are stages none of them.
 */
export async function stageDrops(session: unknown, paths: unknown, classify: Classify): Promise<DropOutcome[]> {
  if (typeof session !== 'string' || rootForSession(session) === undefined) return []
  if (!Array.isArray(paths) || paths.length > MOST_IN_ONE_DROP) return []
  const found = paths.map((path): Found | DropOutcome => {
    // U+FFFD is what a name that is not UTF-8 arrives as, so it may stand for other bytes and
    // resolve to a different file whose name really holds it (PATH-002).
    if (typeof path !== 'string' || !isAbsolute(path) || path.includes('\0') || path.includes('\uFFFD')) {
      return { kind: 'skipped', name: typeof path === 'string' ? basename(path) : '', why: 'unreadable' }
    }
    const name = basename(path)
    let real: string
    try {
      real = realpathSync(path)
    } catch {
      return { kind: 'skipped', name, why: 'unreadable' }
    }
    // A link's target name can be just as lossy as a dropped one.
    if (real.includes('\uFFFD')) return { kind: 'skipped', name, why: 'unreadable' }
    const size = regularFile(real)
    if (size === 'folder') return { kind: 'skipped', name, why: 'folder' }
    if (size === null) return { kind: 'skipped', name, why: 'unreadable' }
    return { path, name, real, size }
  })
  const files = found.filter((each): each is Found => !('kind' in each))
  // Classified by the name the agent will check, which is the resolved one: a link named
  // `shot.png` pointing at `blob` would otherwise pass here and be refused at send.
  let classified: Classified[] | null
  try {
    classified = files.length > 0 ? parseClassified(await classify(files.map((file) => ({ path: file.real, bytes: file.size }))), files.length) : []
  } catch {
    classified = null
  }
  // The session may have closed while the bridge answered, and its grants with it.
  if (rootForSession(session) === undefined) return []
  const held = grants.get(session) ?? new Map<string, Grant>()
  grants.set(session, held)
  let next = 0
  return found.map((each): DropOutcome => {
    if ('kind' in each) return each
    const answer = classified?.[next++]
    if (answer === undefined) return { kind: 'skipped', name: each.name, why: 'unreadable' }
    if (!answer) return { kind: 'named', text: each.path }
    if ('note' in answer) return { kind: 'skipped', name: each.name, why: 'too-large', note: answer.note }
    const id = randomUUID()
    held.set(id, { path: each.real, name: each.name, kind: answer.kind })
    return { kind: 'staged', file: { id, name: each.name, kind: answer.kind, noun: answer.noun } }
  })
}

const KINDS: readonly DropKind[] = ['image', 'pdf', 'text']

/** The bridge's `drops.classify` answer for `count` files, or `null` when it is not one. */
function parseClassified(answer: unknown, count: number): Classified[] | null {
  const files = (answer as { files?: unknown } | null)?.files
  if (!Array.isArray(files) || files.length !== count) return null
  const parsed: Classified[] = []
  for (const file of files) {
    if (file === null) { parsed.push(null); continue }
    const { kind, noun, note } = file as Record<string, unknown>
    if (typeof note === 'string') { parsed.push({ note }); continue }
    if (!KINDS.includes(kind as DropKind) || typeof noun !== 'string') return null
    parsed.push({ kind: kind as DropKind, noun })
  }
  return parsed
}

/**
 * The size of a regular file at a resolved path, `'folder'` for a directory, or `null` otherwise.
 *
 * `lstat` rather than `stat`: the path was resolved when it was granted, so a link standing there
 * now was put there since, and is refused rather than followed.
 */
function regularFile(real: string): number | 'folder' | null {
  try {
    const found = lstatSync(real)
    if (found.isDirectory()) return 'folder'
    return found.isFile() ? found.size : null
  } catch {
    return null
  }
}

/** The grant `id` names in `session`, checked again. Throws `SendRefused` where it no longer holds. */
function liveGrant(session: string, id: unknown): Grant {
  const grant = typeof id === 'string' ? grants.get(session)?.get(id) : undefined
  if (!grant) throw new SendRefused('A dropped file is no longer available. Drop it again.')
  if (typeof regularFile(grant.path) !== 'number') throw new SendRefused(`${grant.name} is no longer there. Drop it again.`)
  return grant
}

/**
 * The marker and path of each file dropped on a `/watch` line, for the bridge to put back into the
 * line (FSWATCH-13). `drops` is the window's list of `{ marker, id }`.
 *
 * The basename names another file, or none, wherever the dropped one is not at the project's root,
 * so the path is read from the grant, checked again. A name the window sent is ignored.
 */
export function droppedPaths(session: string, drops: unknown): { marker: string; name: string }[] {
  if (drops === undefined || drops === null) return []
  if (!Array.isArray(drops) || drops.length > MOST_IN_ONE_DROP) throw new SendRefused('The dropped files could not be read. Drop them again.')
  return drops.map((drop: { marker?: unknown; id?: unknown } | null) => {
    const marker = drop?.marker
    if (typeof marker !== 'string' || marker === '') throw new SendRefused('The dropped files could not be read. Drop them again.')
    return { marker, name: pathInWords(session, liveGrant(session, drop?.id).path) }
  })
}

/**
 * A granted path as the terminal's `name_for` spells one: relative to the session's project where
 * the file is inside it, and absolute otherwise.
 *
 * A relative path the `/watch` parser would read as something other than itself (a leading `@`,
 * `~` or space, or the word `stop`) is written from `./`.
 */
function pathInWords(session: string, real: string): string {
  const root = rootForSession(session)
  if (root === undefined) return real
  let within: string
  try {
    within = relative(realpathSync(root), real)
  } catch {
    return real
  }
  if (within === '..' || within.startsWith(`..${sep}`) || isAbsolute(within)) return real
  return /^(?:[@~\s]|stop\s)/.test(within) ? `.${sep}${within}` : within
}

/**
 * The paths `ids` grant in `session`, split the way `turn.send` takes them: text files in
 * `dropped`, pictures and PDFs in `attachments`, each in the order the ids were given.
 *
 * Throws `SendRefused` for anything that is not a live grant of this session or no longer names
 * what was dropped.
 */
export function dropsFor(session: string, ids: unknown): { dropped: string[]; attachments: string[] } {
  const composed = { dropped: [] as string[], attachments: [] as string[] }
  if (ids === undefined || ids === null) return composed
  if (!Array.isArray(ids) || ids.length > MOST_IN_ONE_DROP) throw new SendRefused('The dropped files could not be read. Drop them again.')
  for (const id of ids) {
    const grant = liveGrant(session, id)
    if (grant.kind === 'text') composed.dropped.push(grant.path)
    else composed.attachments.push(grant.path)
  }
  return composed
}

/**
 * `params` carrying what `ids` grant: text files in `dropped`, and pictures and PDFs as
 * `attachments`. A list with nothing in it is left off.
 */
export function withDrops(session: string, ids: unknown, params: Record<string, unknown>): Record<string, unknown> {
  const { dropped, attachments } = dropsFor(session, ids)
  const already = Array.isArray(params.dropped) ? (params.dropped as string[]) : []
  const carried = { ...params }
  if (already.length + dropped.length > 0) carried.dropped = [...already, ...dropped]
  if (attachments.length > 0) carried.attachments = attachments
  return carried
}

/** Forget a closed session's grants. */
export function forgetDrops(session: string): void {
  grants.delete(session)
}

