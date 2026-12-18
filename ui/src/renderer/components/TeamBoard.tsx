import { useEffect, useRef, useState } from 'react'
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

const order: BoardStatus[] = ['running', 'waiting', 'failed', 'stopped', 'finished']
const names: Record<BoardStatus, string> = {
  running: 'Running', waiting: 'Waiting', finished: 'Finished', failed: 'Failed', stopped: 'Stopped',
}

function summary(board: BoardSnapshot): string {
  const total = board.groups.reduce((n, group) => n + group.count, 0)
  const count = (status: BoardStatus) => board.groups.find(group => group.status === status)?.count ?? 0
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
  const links = (name: string, ids: string[]) => ids.length > 0 &&
    <div className="board-links">{name}{ids.map(id => <button type="button" key={id} onClick={() => follow(id)}>{id}</button>)}</div>
  return <div className="board-detail">
    {links('Depends on', task.dependencies ?? [])}
    {links('Needed by', needed)}
    {task.waiting && links('Blocked by', blockedRoots(board, task))}
    {!task.dependencies?.length && !needed.length && 'Independent task'}
  </div>
}

/** Render only driver-released fields. A delegate ID can recur in the Agents list. */
export function TeamBoard({ board, active, receivedAt, onBack, link, stale, reveal }: {
  board: BoardSnapshot
  active: boolean
  receivedAt?: number
  onBack?: () => void
  link?: BoardConnection
  stale?: boolean
  reveal?: () => void
}): React.JSX.Element {
  const controls = useBoardControls(board, active, link, stale)
  const root = useRef<HTMLElement>(null)
  const [selected, select] = useState<string>()
  const back = useRef<HTMLElement>(null)
  const [expanded, setExpanded] = useState<Partial<Record<BoardStatus, boolean>>>({})
  const [now, setNow] = useState(() => performance.now())
  const ticking = !stale && active && board.groups.some(group => group.status === 'running' && group.count)
  useEffect(() => {
    if (!ticking) return
    const timer = window.setInterval(() => setNow(performance.now()), 1000)
    return () => window.clearInterval(timer)
  }, [ticking])
  useEffect(() => { back.current?.shadowRoot?.querySelector('button')?.focus({ preventScroll: true }) }, [])
  const since = receivedAt === undefined || !ticking ? 0 : Math.max(0, now - receivedAt)
  const total = board.groups.reduce((n, group) => n + group.count, 0)
  const finished = board.groups.find(group => group.status === 'finished')?.count ?? 0
  const follow = (id: string) => {
    const group = board.groups.find(g => g.tasks.some(t => t.id === id))
    if (!group) return
    setExpanded(old => ({ ...old, [group.status]: true }))
    select(id)
    requestAnimationFrame(() => {
      const button = root.current?.querySelector<HTMLButtonElement>(`[data-board-task="${id}"]`)
      button?.scrollIntoView({ block: 'center' })
      button?.focus({ preventScroll: true })
    })
  }
  return <section ref={root} className="team-board" aria-label="Team board" data-test="team-board"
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
      <progress max={total} value={finished} aria-label="Tasks finished" />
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
                onClick={() => select(open ? undefined : task.id)}>
                <Icon name={open ? 'arrow-small-down' : 'arrow-small-right'} />{task.id}
              </button> : <strong>{task.id}</strong>}
              {task.delegate && <span className="num">{task.delegate}{task.timingAvailable !== false && ' · ' + elapsed(Math.floor(millis / 1000))}</span>}
              {!task.delegate && task.timingAvailable === false && status !== 'waiting' && <span className="num" title="Time unavailable">—</span>}
              {wait && <span className="board-wait">{wait}</span>}
              {!!task.previous?.length && <span className="board-wait">Earlier attempts · {task.previous.join(', ')}</span>}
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
export function useTeamBoard(live: Live | null, occupied: boolean, pending: Asking | null, sectionsAsked: number,
  update: (handle: string, action: React.SetStateAction<Live | null>) => void, inSettings: boolean, showSettings: () => void) {
  const [opened, setOpened] = useState<{ handle: string; dialog: boolean } | null>(null)
  const trigger = useRef<HTMLElement>(null)
  const board = live?.board
  const session = live?.handle
  const visible = !!opened && opened.handle === session && !!board
  const stale = live?.boardStale
  // Ignore a late read after a newer event, removal, rewind or replacement.
  const receive = (view: BoardSnapshot | null) => {
    if (!session) return
    update(session, old => old && old.board === board ? receiveBoard(old, view) : old)
  }
  const refresh = () => {
    if (!session || !board?.boardId) return
    void call<{ board: BoardSnapshot | null }>('board.get', { session })
      .then(answer => receive(answer.board))
      .catch(() => update(session, old => old && old.board === board ? { ...old, boardStale: true } : old))
  }
  useEffect(() => {
    if (!inSettings && (stale || !live?.running)) refresh()
  }, [session, inSettings, stale, live?.running])
  useEffect(() => { setOpened(null) }, [session, sectionsAsked])
  useEffect(() => {
    if (!visible || (!opened.dialog && occupied)) setOpened(null)
  }, [visible, occupied, opened])
  const question = pending?.id
  useEffect(() => {
    if (question) setOpened(old => old?.dialog ? null : old)
  }, [question])
  if (!live || !board) return {}
  const close = () => {
    setOpened(null)
    trigger.current?.shadowRoot?.querySelector('button')?.focus({ preventScroll: true })
  }
  const button = <Button ref={trigger} className="team-board-open" size="tiny" kind="plain" data-test="team-board-open" aria-expanded={visible}
    onClick={() => visible ? close() : setOpened({ handle: live.handle, dialog: occupied || window.matchMedia('(max-width: 1120px)').matches })}>
    <Icon name="list-checks" slot="icon-before" />Team board · {stale ? 'Refresh needed' : board.target === 0 ? 'On hold' : summary(board)}
  </Button>
  if (!visible) return { button }
  const reveal = pending?.kind === 'ask' && pending.request.teamAcceptance ? () => {
    if (opened.dialog) close()
    document.dispatchEvent(new CustomEvent('bravebot:reveal-entry', { detail: pending.id }))
    requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-entry-id="${pending.id}"] .choice`)?.focus())
  } : undefined
  const link = { session: live.handle, receive, refresh, positiveTarget: live.boardPositiveTarget,
    settings: () => { close(); showSettings() } }
  const props = { board, active: live.running, receivedAt: live.boardReceivedAt, link, stale, reveal }
  if (!opened.dialog) return { button, panel: <TeamBoard key={board.boardId} {...props} onBack={close} /> }
  return { button, dialog: <Modal title="Team board" onClose={close} list
    actions={<Button kind="filled" onClick={close}>Done</Button>}>
    <TeamBoard key={board.boardId} {...props} />
  </Modal> }
}
