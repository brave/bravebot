import { useEffect, useRef, useState } from 'react'
import type { BoardRetryPreview, BoardSnapshot, BoardTask } from '../../shared/protocol'
import { Button, Icon, Input } from '../nala'
import { call, Unconfigurable } from '../rpc'
import { RequestFailed } from '../rewind'
import { releasesWork } from '../team-board'

type Selection = { board: BoardSnapshot; active: boolean; model?: string | null } & (
  | { kind: 'target'; value: string }
  | { kind: 'retry'; result: BoardRetryPreview }
)

/** Map known refusals to instructions without exposing arbitrary bridge text. */
export function boardProblem(error: unknown): string {
  if (error instanceof Unconfigurable) return 'Set up a model provider in Settings before starting work.'
  if (error instanceof RequestFailed) {
    switch (error.code) {
      case 'board_stale': return 'The board changed. Review the latest tasks and try again.'
      case 'board_disabled': return 'Swarm mode is off. Enable it in Agent settings to start work.'
      case 'board_question_pending': return 'Answer the pending project question in the conversation first.'
      case 'turn_in_flight': return 'A turn is already in progress. Wait for it to finish.'
      case 'agent_missing': return 'The selected agent is unavailable. Check the agent selection.'
      case 'agent_model_unusable': return 'The selected agent cannot use this model. Check the model in Settings.'
      case 'bad_request': return 'The change was refused. Check the target and model selection.'
    }
  }
  return 'Could not confirm the change. Check the latest board before trying again.'
}

function RetryReview({ result, busy, confirm, cancel }: {
  result: BoardRetryPreview; busy: boolean; confirm: () => void; cancel: () => void
}) {
  const list = useRef<HTMLUListElement>(null)
  const offeredList = useRef(false)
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
    <div className="board-retry-footer">
      <p className="board-warning">Earlier writes or external actions may happen again. Normal permissions and remaining limits still apply.</p>
      {!reviewed && <p role="status">Scroll to the end of Affected tasks to continue.</p>}
      <div className="board-actions" onKeyDown={event => {
        if (!reviewed && !offeredList.current && event.key === 'Tab' && !event.shiftKey && !busy && list.current) {
          event.preventDefault()
          offeredList.current = true
          list.current.focus()
        }
      }}>
        <Button size="small" ref={back} kind="plain-faint" isDisabled={busy} onClick={cancel}>Cancel</Button>
        <Button size="small" kind="filled" data-test="board-confirm-retry" isDisabled={!reviewed || busy} onClick={confirm}>Retry task</Button>
      </div>
    </div>
  </div>
}

export interface BoardConnection {
  session: string
  positiveTarget?: number
  model?: string | null
  awaitingStart?: boolean
  starting: (pending: boolean) => void
  refresh: () => Promise<void>
  receive: (snapshot: BoardSnapshot | null) => void
  settings: () => void
}

/** An editor belongs to one snapshot. A changed view or an intervening turn withdraws
 * consent, even if a task with the same name is still on screen. */
export function useBoardControls(board: BoardSnapshot, active: boolean, link?: BoardConnection, stale?: boolean) {
  const [edit, setEdit] = useState<Selection>()
  const [problem, setProblem] = useState('')
  const [sending, setBusy] = useState(false)
  const busy = sending || !!link?.awaitingStart
  const pending = useRef(false)
  const submitted = useRef<string | undefined>(undefined)
  const session = link?.session
  const preview = edit?.kind === 'retry' ? edit.result.preview : undefined
  const current = edit?.board === board && edit.active === active && edit.model === link?.model && !stale ? edit : undefined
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
  const send = async (operation: () => Promise<boolean | void>, startsTurn = false) => {
    if (pending.current || busy) return
    let started = false
    pending.current = true
    if (startsTurn) link.starting(true)
    setBusy(true)
    setProblem('')
    try {
      started = (await operation()) === true
    } catch (error) {
      setEdit(undefined)
      setProblem(boardProblem(error))
      // Keep controls disabled until the read settles. Never replay a mutation.
      await link.refresh()
    } finally {
      // A successful reply can arrive before the lifecycle events. Those events
      // own the handoff to running, even if the editor has since unmounted.
      if (startsTurn && !started) link.starting(false)
      pending.current = false
      setBusy(false)
    }
  }
  const selected = link.model ? { model: link.model } : {}
  const setTarget = (target: number) => {
    const runReady = releasesWork(board, active, target)
    void send(async () => {
      const answer = await call<{ board: BoardSnapshot | null; started: boolean; persisted: boolean | null }>(
        'board.setTarget', { ...request, target, runReady, ...(runReady && selected) })
      setEdit(undefined)
      link.receive(answer.board)
      if (answer.persisted === false) setProblem('Applied for now. This change could not be saved for reopening.')
      return answer.started
    }, runReady)
  }
  const retry = (task: BoardTask) => void send(async () => {
    submitted.current = undefined
    const result = await call<BoardRetryPreview>('board.previewRetry', { ...request, id: task.id })
    if (result.id !== task.id || !result.preview) throw new Error('Stale retry')
    setEdit({ kind: 'retry', board, active, model: link.model, result })
  })
  const cancel = () => setEdit(undefined)
  const change = (target: number) => {
    setProblem('')
    setEdit({ kind: 'target', board, active, model: link.model, value: String(target) })
  }
  const running = board.groups.find(group => group.status === 'running')?.count ?? 0
  if (board.target > 0 && board.groups.every(group => group.status === 'finished' || !group.count)) {
    return { actions: <div className="board-controls">Target {board.target} · No pending work
      {problem && <p role="alert">{problem}</p>}</div> }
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
    {hold && <p className="board-warning">New starts are on hold.{running > 0 && ' Running tasks can finish.'}</p>}
    {board.limit !== undefined && board.limit < board.target && <p>This turn allows up to {board.limit} delegates.</p>}
    {problem && <p role="alert">{problem}</p>}
  </div>

  const rowAction = (task: BoardTask) => !active && !hold && task.retryEligible &&
    <Button kind="outline" size="tiny" isDisabled={busy} data-test="board-retry" onClick={() => retry(task)}>Retry…</Button>
  if (!current) return { actions, rowAction }
  if (current.kind === 'retry') {
    const confirm = () => void send(async () => {
      submitted.current = current.result.preview
      const answer = await call<{ board?: BoardSnapshot | null; started: boolean }>('board.confirmRetry', {
        session, preview: current.result.preview, ...selected,
      })
      setEdit(undefined)
      if (answer.board !== undefined) link.receive(answer.board)
      return answer.started
    }, true)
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
    {running > 0 && valid && target < running && <p>All {running} running tasks can finish. New starts wait until there is room.</p>}
    {!hold && <p>Set zero to hold new starts.</p>}
    {board.limit !== undefined && <p>The turn limit is {board.limit} delegates.</p>}
    {runs && <p className="board-warning">Applying this target starts a new turn and runs ready tasks.</p>}
    <div className="board-actions">
      <Button kind="plain-faint" size="small" onClick={cancel} isDisabled={busy}>Cancel</Button>
      <Button kind="filled" size="small" data-test="board-apply" isDisabled={!valid || busy || (target === board.target && !runs)}
        onClick={() => setTarget(target)}>{runs ? 'Apply and run ready tasks' : 'Apply'}</Button>
    </div>
  </div> }
}
