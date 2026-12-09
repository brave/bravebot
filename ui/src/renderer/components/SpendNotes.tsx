import type { StatsReport } from '../reports'

/**
 * The notes under the Token Spend Across Chats… table: entries that could not be read, the
 * sessions the hit rate leaves out, and the cache misses with no determined cause (SESSION-41).
 * Each is drawn only where the bridge sent its words, so an answer with no misses draws no
 * sentence about them. Kept apart from the dialog so a test can draw it without a window.
 */
export function SpendNotes({ report }: { report: StatsReport }): React.JSX.Element {
  const unreadable = report.unreadable
  const withoutCache = report.withoutCache.note ?? null
  const unexplained = report.cacheMisses?.note ?? null
  return (
    <>
      {unreadable > 0 && (
        <p className="spend-report-note" data-test="spend-report-unreadable">
          {unreadable === 1
            ? '1 entry in the sessions directory could not be read as a record and is not counted.'
            : `${unreadable} entries in the sessions directory could not be read as records and are not counted.`}
        </p>
      )}
      {withoutCache !== null && (
        <p className="spend-report-note" data-test="spend-report-without-cache">{withoutCache}</p>
      )}
      {unexplained !== null && (
        <p className="spend-report-note" data-test="spend-report-unexplained">{unexplained}</p>
      )}
    </>
  )
}
