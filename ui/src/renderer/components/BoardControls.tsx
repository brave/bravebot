import { useEffect, useRef, useState } from 'react'
import type { BoardRetryPreview, BoardSnapshot, BoardTask } from '../../shared/protocol'
import { Button, Icon, Input } from '../nala'
import { call } from '../rpc'
import { releasesWork } from '../team-board'

type Selection = { board: BoardSnapshot; active: boolean } & (
  | { kind: 'target'; value: string }
  | { kind: 'retry'; result: BoardRetryPreview }
)

function RetryReview({ result, busy, confirm, cancel }: {
  result: BoardRetryPreview; busy: boolean; confirm: () => void; cancel: () => void
}) {
  const list = useRef<HTMLUListElement>(null)
  const back = useRef<HTMLElement>(null)
  const [reviewed, setReviewed] = useState(false)
  const check = () => {
    const el = list.current
    setReviewed(!el || el.scrollTop + el.clientHeight >= el.scrollHeight - 1)
  }
  useEffect(() => {
    back.current?.shadowRoot?.querySelector('button')?.focus()
    check()
    const observer = new ResizeObserver(check)
    if (list.current) observer.observe(list.current)
    return () => observer.disconnect()
  }, [])
  return <div className="board-edit" data-test="board-retry-review">
    <strong>Retry <code>{result.id}</code>?</strong>
    <p>The last attempt {result.status}.{result.previous.length > 0 && ' Earlier attempts · ' + result.previous.join(', ') + '.'}</p>
    {result.affected.length > 0 ? <>
      <p>These tasks can start when their dependencies finish.</p>
      <ul ref={list} tabIndex={0} className="board-affected" aria-label="Affected tasks" onScroll={check}>
        {result.affected.map(id => <li key={id}>{id}</li>)}
      </ul>
    </> : <p>No waiting tasks depend on this attempt.</p>}
    <p className="board-warning">Earlier writes or external actions may happen again. Normal permissions and remaining limits still apply.</p>
    {!reviewed && <p>Review the full list to continue.</p>}
    <div className="board-actions">
      <Button size="small" ref={back} kind="plain-faint" isDisabled={busy} onClick={cancel}>Cancel</Button>
      <Button size="small" kind="filled" data-test="board-confirm-retry" isDisabled={!reviewed || busy} onClick={confirm}>Retry task</Button>
    </div>
  </div>
}

export interface BoardConnection {
  session: string
  positiveTarget?: number
  refresh: () => void
  receive: (snapshot: BoardSnapshot | null) => void
  settings: () => void
}

/** An editor belongs to one snapshot. A changed view or an intervening turn withdraws
 * consent, even if a task with the same name is still on screen. */
export function useBoardControls(board: BoardSnapshot, active: boolean, link?: BoardConnection, stale?: boolean) {
  const [edit, setEdit] = useState<Selection>()
  const [problem, setProblem] = useState('')
  const [busy, setBusy] = useState(false)
  const pending = useRef(false)
  const submitted = useRef<string | undefined>(undefined)
  const session = link?.session
  const preview = edit?.kind === 'retry' ? edit.result.preview : undefined
  const current = edit?.board === board && edit.active === active && !stale ? edit : undefined
  const targetInput = useRef<HTMLElement>(null)
  useEffect(() => {
    if (current?.kind === 'target') targetInput.current?.shadowRoot?.querySelector('input')?.focus()
  }, [current?.kind])
  useEffect(() => {
    if (edit && !current) {
      setEdit(undefined)
      if (!pending.current) setProblem('The board changed. Review its current state and try again.')
    }
  }, [board, edit, current])
  useEffect(() => () => {
    if (preview && session && submitted.current !== preview) void call('board.cancelRetry', { session, preview }).catch(() => {})
  }, [preview, session])

  if (!link) return {}
  if (stale) return { actions: <div className="board-actions" role="status">Updates unavailable
    <Button size="tiny" kind="outline" onClick={link.refresh}>Refresh</Button></div> }
  if (board.swarm === false) return { actions: <div className="board-actions">Swarm is off
    <Button kind="plain" size="tiny" onClick={link.settings}>Agent settings</Button></div> }
  if (!board.controls || board.target === undefined || !board.boardId || board.sequence === undefined) return {}

  const request = { session, boardId: board.boardId, sequence: board.sequence }
  const send = async (operation: () => Promise<void>) => {
    if (pending.current) return
    pending.current = true
    setBusy(true)
    setProblem('')
    try {
      await operation()
    } catch {
      setEdit(undefined)
      setProblem('Could not confirm the change. Check the latest board before trying again.')
      link.refresh()
    } finally {
      pending.current = false
      setBusy(false)
    }
  }
  const setTarget = (target: number) => void send(async () => {
    const runReady = releasesWork(board, active, target)
    const answer = await call<{ board: BoardSnapshot | null; started: boolean; persisted: boolean | null }>(
      'board.setTarget', { ...request, target, runReady })
    setEdit(undefined)
    if (!answer.started) link.receive(answer.board)
    if (answer.persisted === false) setProblem('Applied for now. This change could not be saved for reopening.')
  })
  const retry = (task: BoardTask) => void send(async () => {
    submitted.current = undefined
    const result = await call<BoardRetryPreview>('board.previewRetry', { ...request, id: task.id })
    if (result.id !== task.id || !result.preview) throw new Error('Stale retry')
    setEdit({ kind: 'retry', board, active, result })
  })
  const cancel = () => setEdit(undefined)
  const change = (target: number) => {
    setProblem('')
    setEdit({ kind: 'target', board, active, value: String(target) })
  }
  const hold = board.target === 0
  const actions = <div className="board-controls">
    <div className="board-actions">
      <span className="num">Target <b>{board.target}</b></span>
      {!hold && <Button size="tiny" kind="plain" data-test="board-edit-target" isDisabled={busy}
        onClick={() => change(board.target!)}>Change</Button>}
      <Button size="tiny" kind="outline" className="board-hold" data-test="board-hold" isDisabled={busy}
        onClick={() => hold ? change(link.positiveTarget || 1) : setTarget(0)}>
        <Icon slot="icon-before" name={hold ? 'play-filled' : 'pause-filled'} />{hold ? 'Resume…' : 'Hold new starts'}
      </Button>
    </div>
    {hold && <p className="board-warning">New starts are on hold. Running tasks can finish.</p>}
    {board.limit !== undefined && board.limit < board.target && <p>This turn allows up to {board.limit} delegates.</p>}
    {problem && <p role="alert">{problem}</p>}
  </div>

  const rowAction = (task: BoardTask) => !active && !hold && task.retryEligible &&
    <Button kind="outline" size="tiny" isDisabled={busy} data-test="board-retry" onClick={() => retry(task)}>Retry…</Button>
  if (!current) return { actions, rowAction }
  if (current.kind === 'retry') {
    const confirm = () => void send(async () => {
      submitted.current = current.result.preview
      await call('board.confirmRetry', { session, preview: current.result.preview })
      setEdit(undefined)
    })
    return { cancel, editor: <RetryReview result={current.result} busy={busy} confirm={confirm} cancel={cancel} /> }
  }
  const target = Number(current.value)
  const valid = /^\d{1,2}$/.test(current.value) && target <= 64 && (!hold || target > 0)
  const runs = valid && releasesWork(board, active, target)
  return { cancel, editor: <div className="board-edit" data-test="board-target-editor">
    <strong>{hold ? 'Resume new tasks' : 'Change running target'}</strong>
    <Input ref={targetInput} autofocus size="small" type="number" min={hold ? 1 : 0} max={64} step={1} disabled={busy}
      value={current.value} data-test="board-target-input" onInput={({ value }) => setEdit({ ...current, value: String(value) })}>
      <span slot="label">Concurrent tasks ({hold ? 1 : 0}–64)</span>
    </Input>
    <p>Lowering the target lets running tasks finish.{!hold && ' Set zero to hold new starts.'}</p>
    {board.limit !== undefined && <p>The turn limit is {board.limit} delegates.</p>}
    {runs && <p className="board-warning">Applying this target starts a new turn and runs ready tasks.</p>}
    <div className="board-actions">
      <Button kind="plain-faint" size="small" onClick={cancel} isDisabled={busy}>Cancel</Button>
      <Button kind="filled" size="small" data-test="board-apply" isDisabled={!valid || busy || (target === board.target && !runs)}
        onClick={() => setTarget(target)}>{runs ? 'Apply and run ready tasks' : 'Apply'}</Button>
    </div>
  </div> }
}
