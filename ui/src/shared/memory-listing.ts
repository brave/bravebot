/**
 * The answer to `memory.list` (MEMORY-12): each definition's memory path and what the map says of
 * it, as the terminal's `/memory` lists it. The bridge builds the listing
 * (crates/ui-bridge/src/memories.rs) without reading any memory file, and nothing here reads one.
 *
 * The sentences say the same as the terminal's `memory-*` notes in crates/i18n/locales/en-US.ftl.
 * The window draws the name and the path apart, so a standing sentence starts after the path.
 */

/** What the map says of a memory path, as `memory.list` spells it. */
export type MemoryStanding = 'withheld' | 'notRead' | 'empty' | 'kept'

/** One definition's memory. */
export interface ListedMemory {
  name: string
  /** The absolute path, spelled as the `permissions.list` rows spell one. */
  path: string
  standing: MemoryStanding
  /** The record of paths a write left untrusted still names this path. */
  recorded: boolean
}

/** What `memory.list` answers. */
export interface MemoryListing {
  memories: ListedMemory[]
  /** The definitions that keep no memory because the working directory is the home directory. */
  left: string[]
}

const STANDINGS: readonly string[] = ['withheld', 'notRead', 'empty', 'kept']

/**
 * The listing in `value`, or null when it is not a `memory.list` answer, as from an older bridge.
 * An entry with a standing this window does not know, or with a field of the wrong type, is
 * dropped.
 */
export function parseMemoryListing(value: unknown): MemoryListing | null {
  if (typeof value !== 'object' || value === null) return null
  const { memories, left } = value as { memories?: unknown; left?: unknown }
  if (!Array.isArray(memories) || !Array.isArray(left)) return null
  const listed: ListedMemory[] = []
  for (const entry of memories) {
    if (typeof entry !== 'object' || entry === null) continue
    const { name, path, standing, recorded } = entry as Record<string, unknown>
    if (typeof name !== 'string' || typeof path !== 'string' || typeof recorded !== 'boolean') continue
    if (typeof standing !== 'string' || !STANDINGS.includes(standing)) continue
    listed.push({ name, path, standing: standing as MemoryStanding, recorded })
  }
  return { memories: listed, left: left.filter((name): name is string => typeof name === 'string') }
}

/**
 * The entry `listing` holds for the definition named `definition`, or null when there is no
 * listing, no definition, or no entry for it. A bot's panel uses it to learn its memory's standing.
 */
export function listedFor(listing: MemoryListing | null, definition: string | null): ListedMemory | null {
  if (!listing || definition === null) return null
  return listing.memories.find((entry) => entry.name === definition) ?? null
}

/** What the map says of `entry`'s path, in the terminal's five cases. */
export function standingSentence(entry: Pick<ListedMemory, 'standing' | 'recorded'>): string {
  switch (entry.standing) {
    case 'withheld':
      return entry.recorded
        ? 'Withheld, since a write left that path untrusted and the record of it still names the path'
        : 'Withheld, since the map does not trust that path'
    case 'notRead':
      return 'Not read, since it is a link, is reached through one or is not a file'
    case 'empty':
      return 'Nothing kept there yet'
    case 'kept':
      return 'A file is kept there'
  }
}

/** The one note naming the definitions left without a memory, or null when there are none. */
export function leftSentence(names: readonly string[]): string | null {
  if (names.length === 0) return null
  return `Definitions that keep no memory because this session's working directory is your home directory, or is ~/.bravebot or inside it: ${names.join(', ')}. Start bravebot in a project directory to give them one`
}
