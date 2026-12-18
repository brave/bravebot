import { useEffect, useRef } from 'react'
import { isConfined } from '../../shared/protocol'
import type { Entry } from '../transcript'
import { Icon } from '../nala'

type Call = Extract<Entry, { kind: 'tool' }>
type Group = { kind: 'refusals'; entries: Call[] } | { kind: 'one'; entry: Entry }

export function boardRefusal({ activity, landing }: Call): boolean {
  return !!activity.boardOperation && activity.failed && activity.note !== null &&
    !activity.untrusted && !activity.changes.length && !(landing && isConfined(landing))
}

/** Group only adjacent refusals of the same board operation. Keep every call ID
 * and its own explanation available to transcript search and disclosure. */
export function groupBoardCalls(entries: Entry[]): Group[] {
  const groups: Group[] = []
  for (const entry of entries) {
    const last = groups.at(-1)
    if (entry.kind !== 'tool' || !boardRefusal(entry)) groups.push({ kind: 'one', entry })
    else if (last?.kind === 'refusals' && last.entries[0]?.activity.boardOperation === entry.activity.boardOperation) {
      last.entries.push(entry)
    } else groups.push({ kind: 'refusals', entries: [entry] })
  }
  return groups
}

export function BoardNotice({ entries, single }: { entries: Call[]; single?: boolean }) {
  const details = useRef<HTMLDetailsElement>(null)
  useEffect(() => {
    const reveal = (event: Event) => {
      if (details.current && entries.some(entry => entry.id === (event as CustomEvent<string>).detail)) {
        details.current.open = true
      }
    }
    document.addEventListener('bravebot:reveal-entry', reveal)
    return () => document.removeEventListener('bravebot:reveal-entry', reveal)
  }, [entries])
  const operation = entries[0]?.activity.boardOperation
  const title = operation === 'status' ? 'Couldn’t check the board'
    : operation === 'append' || operation === 'emptyAppend' ? 'No tasks added' : 'Board unchanged'
  return <details ref={details} className="board-notice" data-test="board-notice">
    <summary>
      <Icon name="warning-triangle-outline" />
      <strong>Team board</strong>
      <span>{title}</span>
      <span className="board-attempts">{entries.length > 1 ? entries.length + ' attempts' : 'Details'}</span>
      <Icon name="arrow-small-right" />
    </summary>
    {operation === 'emptyAppend' && <p>The planner sent an empty update. Existing tasks are unchanged.</p>}
    <ol>{entries.map(({ id, activity }) => <li key={id} data-entry-id={single ? undefined : id}>
      {activity.why && <strong>{activity.why}</strong>}
      <span>{activity.note}</span>
    </li>)}</ol>
  </details>
}
