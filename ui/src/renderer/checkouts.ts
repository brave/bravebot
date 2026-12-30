import type { CheckoutRow } from '../shared/protocol'

/*
 * What the checkouts dialog says about a kept checkout. Everything here is the driver's record of
 * it: the names are the ones the delegate's planner typed, and no file in the checkout is read.
 */

/** Enough of a commit to tell two apart, as git abbreviates a long one. */
export const shortCommit = (commit: string): string => commit.slice(0, 12)

const grouped = new Intl.NumberFormat('en-US')

/**
 * What it takes on disk, in the bytes the bridge counted. The window converts to no larger unit: a
 * size said in one is the bridge's sentence, from the catalogs the terminal reads. Where only part
 * was measured the figure is a lower bound, and says so.
 */
export function sizeWords(bytes: number | null, whole: boolean): string {
  if (bytes === null) return 'Size not measured'
  const words = `${grouped.format(bytes)} ${bytes === 1 ? 'byte' : 'bytes'} on disk`
  return whole ? words : `At least ${words}`
}

/** What was written in it, one sentence a line. */
export function writtenLines(row: CheckoutRow): string[] {
  const lines: string[] = []
  if (row.written.length > 0) {
    const more = row.writtenMore > 0 ? ` and ${row.writtenMore} more` : ''
    lines.push(`Written: ${row.written.join(', ')}${more}`)
  }
  if (row.referenced > 0) {
    lines.push(row.referenced === 1
      ? '1 write through a reference, whose path was not recorded'
      : `${row.referenced} writes through a reference, whose paths were not recorded`)
  }
  if (lines.length === 0) lines.push(row.workedIn ? 'No written file was recorded' : 'Nothing was recorded done in it')
  return lines
}
