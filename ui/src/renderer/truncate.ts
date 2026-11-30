/**
 * A path shortened in the middle, so the filename survives.
 *
 * Ellipsising on the right drops the one part of a path somebody is reading for. This keeps the
 * last segment whole and as much of the front as fits, and callers put the whole path in a
 * tooltip. A filename longer than the budget on its own is itself cut in the middle.
 */
export function middleTruncate(path: string, max: number): string {
  if (path.length <= max) return path
  if (max < 5) return `${path.slice(0, Math.max(0, max - 1))}…`
  const slash = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'))
  const name = slash >= 0 ? path.slice(slash) : path
  if (name.length + 4 >= max) {
    const keep = max - 1
    const tail = Math.ceil(keep / 2)
    return `${path.slice(0, keep - tail)}…${path.slice(path.length - tail)}`
  }
  return `${path.slice(0, max - name.length - 1)}…${name}`
}

/**
 * A path shortened in the middle to `max` characters, keeping its last `segments` segments whole
 * where they fit (`agent-memory/reviewer/MEMORY.md` keeps `reviewer/MEMORY.md`). Where they do not,
 * it is `middleTruncate`, which keeps the filename.
 */
export function middleTruncateKeeping(path: string, max: number, segments = 2): string {
  if (path.length <= max) return path
  let cut = path.length
  for (let left = segments; left > 0 && cut > 0; left--) {
    cut = Math.max(path.lastIndexOf('/', cut - 1), path.lastIndexOf('\\', cut - 1))
    if (cut < 0) return middleTruncate(path, max)
  }
  const tail = path.slice(cut)
  if (tail.length + 4 >= max) return middleTruncate(path, max)
  return `${path.slice(0, max - tail.length - 1)}…${tail}`
}

/**
 * The longest `middleTruncateKeeping` cut of `path` that `fits`, found by halving: `fits` is asked
 * of at most a dozen candidates for a path of a few thousand characters.
 */
export function fitPath(path: string, fits: (text: string) => boolean, segments = 2): string {
  if (fits(path)) return path
  let low = 1
  let high = path.length - 1
  let best = middleTruncateKeeping(path, 1, segments)
  while (low <= high) {
    const middle = (low + high) >> 1
    const cut = middleTruncateKeeping(path, middle, segments)
    if (fits(cut)) { best = cut; low = middle + 1 } else high = middle - 1
  }
  return best
}
