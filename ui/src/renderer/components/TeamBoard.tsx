import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { BoardSnapshot, BoardStatus, BoardTask } from '../../shared/protocol'
import type { Live } from '../live'
import type { Asking } from '../transcript'
import { call } from '../rpc'
import { blockedRoots, receiveBoard } from '../team-board'
import { Button, Collapse, Icon, Label } from '../nala'
import { elapsed } from '../reports'
import { IconButton } from './IconButton'
import { Modal } from './Modal'
import { type BoardConnection, useBoardControls } from './BoardControls'

const emptyBoard: BoardSnapshot = { groups: [] }
const order: BoardStatus[] = ['running', 'waiting', 'failed', 'stopped', 'finished']
const names: Record<BoardStatus, string> = {
  running: 'Running', waiting: 'Waiting', finished: 'Finished', failed: 'Failed', stopped: 'Stopped',
}

function summary(board: BoardSnapshot): string {
  const total = board.groups.reduce((n, group) => n + group.count, 0)
  const count = (status: BoardStatus) => board.groups.find(group => group.status === status)?.count ?? 0
  if (!total) return 'No tasks yet'
  if (total === count('finished')) return 'All tasks finished'
  const parts = [`${count('finished')} of ${total} finished`]
  for (const status of ['running', 'failed', 'stopped'] as const) {
    if (count(status)) parts.push(`${count(status)} ${status}`)
  }
  return parts.join(' · ')
}

function waitReason(task: BoardTask, active: boolean, target?: number): string | null {
  const wait = task.waiting
  if (!wait) return null
  if (task.requiresAcceptance) return 'Requires acceptance'
  if (wait === 'slot' && target === 0) return 'New starts on hold'
  if (wait === 'slot') return active ? 'Waiting for a slot' : 'Ready for next turn'
  const blocked = new Set(wait.blockedBy)
  const unfinished = wait.unfinished.filter(id => !blocked.has(id))
  return [
    blocked.size && `Blocked by ${[...blocked].join(', ')}`,
    unfinished.length && `Waiting for ${unfinished.join(', ')}`,
  ].filter(Boolean).join(' · ') || 'Waiting'
}

function Relations({ board, task, follow }: { board: BoardSnapshot; task: BoardTask; follow: (id: string) => void }) {
  const needed = board.groups.flatMap(group => group.tasks.filter(row => row.dependencies?.includes(task.id)).map(row => row.id))
  const unfinished = new Set(task.waiting && task.waiting !== 'slot' ? task.waiting.unfinished : [])
  const links = (name: string, ids: string[]) => ids.length > 0 &&
    <div className="board-links">{name}{ids.map(id => <button type="button" key={id} onClick={() => follow(id)}
      data-unfinished={unfinished.has(id) || undefined} aria-description={unfinished.has(id) ? 'Unfinished prerequisite' : undefined}>
      {unfinished.has(id) && <Icon name="clock" aria-hidden="true" />}{id}</button>)}</div>
  return <div className="board-detail">
    {links('Depends on', task.dependencies ?? [])}
    {links('Needed by', needed)}
    {task.waiting && links('Blocked by', blockedRoots(board, task))}
    {!task.dependencies?.length && !needed.length && 'Independent task'}
  </div>
}

/** Render only driver-released fields. A delegate ID can recur in the Agents list. */
export function TeamBoard({ board, active, receivedAt, onBack, link, stale, reveal, navigation, automatic }: {
  board: BoardSnapshot
  active: boolean
  receivedAt?: number
  automatic?: boolean
  onBack?: () => void
  link?: BoardConnection
  stale?: boolean
  reveal?: () => void
  navigation?: { trail: string[]; visit: (ids: string[]) => void }
}): React.JSX.Element {
  const controls = useBoardControls(board, active, link, stale)
  const root = useRef<HTMLElement>(null)
  const [local, setLocal] = useState<string[]>([])
  const { trail, visit } = navigation ?? { trail: local, visit: setLocal }
  const selected = trail.at(-1)
  const previous = trail.at(-2)
  const focused = useRef<{ element: HTMLElement; id: string } | null>(null)
  const back = useRef<HTMLElement>(null)
  const [expanded, setExpanded] = useState<Partial<Record<BoardStatus, boolean>>>(() => ({
    finished: board.groups.some(group => group.status === 'finished' && group.tasks.some(task => task.id === selected)),
  }))
  const [now, setNow] = useState(() => performance.now())
  const ticking = !stale && active && board.groups.some(group => group.status === 'running' && group.count)
  useEffect(() => {
    if (!ticking) return
    const timer = window.setInterval(() => setNow(performance.now()), 1000)
    return () => window.clearInterval(timer)
  }, [ticking])
  const taskButton = (id: string) => root.current?.querySelector<HTMLButtonElement>(`[data-board-task="${id}"]`)
  // Reparenting a task destroys its button. Only repair focus when it was lost with that row.
  useLayoutEffect(() => {
    const held = focused.current
    if (!held || held.element.isConnected) return
    focused.current = null
    if (document.activeElement !== document.body) return
    const button = taskButton(held.id)
    const group = button?.closest<HTMLElement>('[data-status]')?.dataset.status as BoardStatus | undefined
    if (button && group && (expanded[group] ?? true)) button.focus()
    else button?.closest('leo-collapse')?.shadowRoot?.querySelector('summary')?.focus()
  }, [board, expanded])
  useEffect(() => {
    if (automatic) return
    const frame = requestAnimationFrame(() => {
      const target = selected ? taskButton(selected) : back.current?.shadowRoot?.querySelector('button')
      if (target && (document.activeElement === document.body || document.activeElement?.matches('[data-test="team-board-open"]') ||
          root.current?.closest('[role="dialog"]'))) target.focus({ preventScroll: !selected })
    })
    return () => cancelAnimationFrame(frame)
  }, [])
  const since = receivedAt === undefined || !ticking ? 0 : Math.max(0, now - receivedAt)
  const total = board.groups.reduce((n, group) => n + group.count, 0)
  const finished = board.groups.find(group => group.status === 'finished')?.count ?? 0
  const follow = (id: string, returning = false) => {
    const group = board.groups.find(g => g.tasks.some(t => t.id === id))
    if (!group) return
    setExpanded(old => ({ ...old, [group.status]: true }))
    visit(returning ? trail.slice(0, -1) : [...trail.slice(-63), id])
    requestAnimationFrame(() => {
      const button = taskButton(id)
      button?.scrollIntoView({ block: 'center' })
      button?.focus({ preventScroll: true })
    })
  }
  return <section ref={root} className="team-board" aria-label="Team board" data-test="team-board"
    onFocusCapture={event => {
      const id = event.target.closest('li')?.querySelector<HTMLElement>('[data-board-task]')?.dataset.boardTask
      focused.current = id ? { element: event.target, id } : null
    }}
    onKeyDown={event => {
      const dismiss = controls.cancel ?? onBack
      if (dismiss && event.key === 'Escape') {
        event.stopPropagation()
        event.preventDefault()
        dismiss()
      }
    }}>
    <div className="team-board-heading">
      {onBack && <div className="inspector-title">
        <IconButton ref={back} icon="arrow-left" label="Back to context" tooltip={false} onClick={onBack} data-test="team-board-back" />
        <strong>Team board</strong>
      </div>}
      <div role="status">{stale ? 'Last known state' : summary(board)}</div>
      {total > 0 ? <progress max={total} value={finished} aria-label="Tasks finished" /> :
        <p>When the planner adds tasks, their progress and dependencies will appear here.</p>}
      {controls.actions}
      {reveal && <Button kind="plain" size="tiny" onClick={reveal} data-test="board-question">View acceptance question</Button>}
    </div>
    {controls.editor ?? order.map(status => {
      const group = board.groups.find(row => row.status === status)
      if (!group?.count) return null
      return <section className="panel" key={status} data-status={status}>
        <Collapse className="flat-collapse panel-collapse" isOpen={expanded[status] ?? status !== 'finished'}
          onToggle={({ open }) => setExpanded(old => old[status] === open ? old : { ...old, [status]: open })}>
          <span slot="title" className="panel-title">{names[status]} <Label color="neutral" className="count num">{group.count}</Label></span>
          <ul>{group.tasks.map(task => {
            const wait = waitReason(task, active, board.target)
            const millis = task.elapsedMillis + (status === 'running' ? since : 0)
            const open = task.id === selected
            return <li key={task.id}>
              {task.dependencies ? <button className="board-task" data-board-task={task.id} aria-expanded={open}
                onClick={() => visit(open ? [] : [task.id])}>
                <Icon name={open ? 'arrow-small-down' : 'arrow-small-right'} />{task.id}
              </button> : <strong>{task.id}</strong>}
              {task.delegate && <span className="num">{task.delegate}{task.timingAvailable !== false && ' · ' + elapsed(Math.floor(millis / 1000))}</span>}
              {!task.delegate && task.timingAvailable === false && status !== 'waiting' && <span className="num" title="Time unavailable">—</span>}
              {wait && <span className="board-wait">{wait}</span>}
              {!!task.previous?.length && <span className="board-wait">Earlier attempts · {task.previous.join(', ')}</span>}
              {open && previous && <button type="button" className="board-return" onClick={() => follow(previous, true)}>
                <Icon name="arrow-left" />Back to {previous}</button>}
              {open && <Relations board={board} task={task} follow={follow} />}
              {controls.rowAction?.(task)}
            </li>
          })}</ul>
        </Collapse>
      </section>
    })}
  </section>
}

/** Keep the user's inspector mounted. A dialog on compact layouts gives way to new approvals. */
export function useTeamBoard(live: Live | null, occupied: boolean, folded: boolean, toggle: (side: 'right') => void,
  pending: Asking | null, sectionsAsked: number, update: (handle: string, action: React.SetStateAction<Live | null>) => void,
  inSettings: boolean, showSettings: () => void) {
  const [opened, setOpened] = useState<{ handle: string; wasFolded: boolean; automatic?: boolean } | null>(null)
  const [trail, visit] = useState<string[]>([])
  const [narrow, setNarrow] = useState(() => window.innerWidth <= 1120)
  const trigger = useRef<HTMLElement>(null)
  const board = live?.board ?? (live?.boardUsed ? emptyBoard : undefined)
  const session = live?.handle
  const visible = !!opened && opened.handle === session && !!board
  const dialog = occupied || narrow
  const stale = live?.boardStale
  const reads = useRef(new Map<string, Promise<void>>())
  // A session switch must never route a response to the new chat. An event, rewind
  // or replacement that arrived during the read takes precedence over its answer.
  const receive = (view: BoardSnapshot | null) => {
    if (!session) return
    update(session, old => old && old.board === live?.board ? receiveBoard(old, view) : old)
  }
  const refresh = (): Promise<void> => {
    if (!session || (!live?.board?.boardId && !live?.boardSupported)) return Promise.resolve()
    const existing = reads.current.get(session)
    if (existing) return existing
    const request = call<{ board: BoardSnapshot | null }>('board.get', { session })
      .then(answer => receive(answer.board))
      .catch(() => update(session, old => old && old.board === live?.board && board ? { ...old, boardStale: true } : old))
      .finally(() => { reads.current.delete(session) })
    reads.current.set(session, request)
    return request
  }
  // Open and fork already carry a snapshot. Only reconcile a stale view, a return
  // from settings, or a turn ending (even if its first board event was lost).
  // A failed read sets stale but must never trigger another read on its own.
  const previous = useRef<{ session?: string; running?: boolean; inSettings: boolean } | null>(null)
  useEffect(() => {
    const before = previous.current
    previous.current = { session, running: live?.running, inSettings }
    if (inSettings || live?.running) return
    const same = before?.session === session
    if (same ? before?.running || (before?.inSettings && board) : stale) void refresh()
  }, [session, inSettings, live?.running])
  useEffect(() => {
    const resize = () => setNarrow(window.innerWidth <= 1120)
    window.addEventListener('resize', resize)
    return () => window.removeEventListener('resize', resize)
  }, [])
  useEffect(() => { setOpened(null) }, [session, sectionsAsked])
  // React only to the first board call of the foreground turn. A close is
  // deliberate. Later snapshots, repeats and session switches must respect it.
  const foreground = useRef(session)
  useEffect(() => {
    const same = foreground.current === session
    foreground.current = session
    if (!session || !same || !live?.boardUsed || dialog || inSettings || pending || visible) return
    setOpened({ handle: session, wasFolded: folded, automatic: true })
  }, [session, live?.boardUsed])
  useEffect(() => { if (!board) setOpened(null) }, [board])
  useEffect(() => { visit([]) }, [session, board?.boardId, visible])
  // The columns hook folds the inspector on entry to compact mode. Reopen it on
  // return to wide mode, unless the person deliberately folded the docked board.
  const docked = useRef(false)
  const restore = useRef(false)
  useLayoutEffect(() => {
    if (visible && !dialog) {
      restore.current = opened.wasFolded
      if (folded && window.innerWidth > 1120) {
        if (docked.current) setOpened(null)
        else toggle('right')
      }
    } else if (!visible) {
      if (restore.current && !folded && !dialog) toggle('right')
      restore.current = false
    }
    docked.current = visible && !dialog
  }, [visible, dialog, folded, opened, toggle])
  useEffect(() => {
    if (pending && dialog) setOpened(null)
  }, [pending?.id, dialog])
  if (!live || !board) return {}
  const close = () => {
    setOpened(null)
    trigger.current?.shadowRoot?.querySelector('button')?.focus({ preventScroll: true })
  }
  const running = board.groups.find(group => group.status === 'running')?.count ?? 0
  const status = stale ? 'Refresh needed' : board.target === 0 ? 'On hold' : running ? running + ' running' : summary(board)
  const button = <Button ref={trigger} className="team-board-open" size="tiny" kind="plain" data-test="team-board-open" aria-expanded={visible}
    onClick={() => visible ? close() : setOpened({ handle: live.handle, wasFolded: folded })}>
    <Icon name="list-checks" slot="icon-before" />Team board<span className="board-summary"> · {status}</span>
  </Button>
  if (!visible) return { button }
  const reveal = pending?.kind === 'ask' && pending.request.teamAcceptance ? () => {
    if (dialog) close()
    document.dispatchEvent(new CustomEvent('bravebot:reveal-entry', { detail: pending.id }))
    requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-entry-id="${pending.id}"] .choice`)?.focus())
  } : undefined
  const link = { session: live.handle, model: live.model, receive, refresh, positiveTarget: live.boardPositiveTarget,
    awaitingStart: live.boardStarting,
    starting: (pending: boolean) => update(live.handle, old => old ? { ...old, boardStarting: pending } : old),
    settings: () => { close(); showSettings() } }
  const props = { board, active: live.running, receivedAt: live.boardReceivedAt, link, stale, reveal, navigation: { trail, visit } }
  if (!dialog) return { button, panel: <TeamBoard key={board.boardId} {...props} automatic={opened.automatic} onBack={close} /> }
  return { button, dialog: <Modal title="Team board" onClose={close} list
    actions={<Button kind="filled" onClick={close}>Done</Button>}>
    <TeamBoard key={board.boardId} {...props} />
  </Modal> }
}
