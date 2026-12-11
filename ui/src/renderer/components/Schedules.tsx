import { useCallback, useEffect, useRef, useState } from 'react'
import {
  parseScheduleFinished, parseScheduleList,
  type ScheduleEntry, type ScheduleList, type ScheduleMode, type ScheduleOutcome, type ScheduleRun,
} from '../../shared/schedule'
import type { BridgeEvent } from '../../shared/protocol'
import { useDelayedFlag } from '../hooks'
import { Alert, Button, Icon, Label } from '../nala'
import { call } from '../request'
import { SettingsGroup } from './SettingsGroup'
import { Skeleton } from './Skeleton'

const OUTCOME_COLOR: Record<ScheduleOutcome, 'green' | 'neutral' | 'red' | 'yellow'> = {
  reported: 'green',
  quiet: 'neutral',
  failed: 'red',
  refused: 'yellow',
  skipped: 'neutral',
}

const OUTCOME_MODE: Record<ScheduleOutcome, 'outline' | 'loud'> = {
  reported: 'outline',
  quiet: 'outline',
  failed: 'loud',
  refused: 'outline',
  skipped: 'outline',
}

const OUTCOME_LABEL: Record<ScheduleOutcome, string> = {
  reported: 'Reported',
  quiet: 'Quiet',
  failed: 'Failed',
  refused: 'Refused',
  skipped: 'Skipped',
}

const MODE_LABEL: Record<ScheduleMode, string> = {
  read: 'Read only',
  'accept-edits': 'Accept edits',
  bypass: 'Bypass permissions',
}

/**
 * The Schedules page of Settings: lists recurring entries managed by `bravebot-schedule`, shows
 * each entry's health standing (including 3-strikes escalation), any pending question with Clear,
 * recent outcome pills, and Pause/Resume and Run now controls (docs/specs/schedule.md).
 *
 * All schedule state and health rules live in Rust (`crates/schedule`); this view renders the
 * bridge's payload as plain text and sends explicit user actions back through `schedule.*`.
 */
export function Schedules(): React.JSX.Element {
  const [list, setList] = useState<ScheduleList | null>(null)
  const [problem, setProblem] = useState('')
  const [status, setStatus] = useState<{ tone: 'success' | 'info' | 'error'; text: string } | null>(null)
  const [loading, setLoading] = useState(false)
  const [mutating, setMutating] = useState(false)
  // Entry id -> Unix seconds when `runNow` started it, so a refresh clears only runs whose new
  // outcome has landed instead of clearing other runs still in progress.
  const [runningSince, setRunningSince] = useState<ReadonlyMap<string, number>>(() => new Map())
  const showLoading = useDelayedFlag(loading && !list)

  const alive = useRef(true)
  // Independent sequence counters for list fetches and mutations so a `schedule.finished`-triggered
  // refresh cannot discard a concurrent mutation's error or status notice, while a completed
  // mutation still invalidates older in-flight fetches.
  const fetchSeq = useRef(0)
  const mutateSeq = useRef(0)
  // In-flight counters cleared unconditionally in `finally` so overlapping fetch + mutation calls
  // can never leave controls stuck disabled.
  const loadingCount = useRef(0)
  const mutatingCount = useRef(0)
  // Entries whose `schedule.finished` arrived before `schedule.run` resolved (matching `Plugins.tsx`).
  const ended = useRef(new Set<string>())

  const fetchList = useCallback(async (clearProblem = true) => {
    const seq = ++fetchSeq.current
    loadingCount.current += 1
    setLoading(true)
    if (clearProblem) setProblem('')
    try {
      const parsed = parseScheduleList(await call<unknown>('schedule.list', {}))
      if (!alive.current || fetchSeq.current !== seq) return
      if (!parsed) {
        throw new Error('This agent answered with a schedule list this window cannot read. Rebuild or reinstall the app, then retry.')
      }
      setList(parsed)
      // Reconcile any entry whose `schedule.finished` event was dropped or routed elsewhere,
      // while preserving other entries that are still running.
      const byId = new Map(parsed.schedules.map((item) => [item.id, item]))
      setRunningSince((old) => {
        if (old.size === 0) return old
        const next = new Map<string, number>()
        for (const [id, startedAt] of old) {
          const item = byId.get(id)
          if (!item || item.paused) continue
          const newest = item.recent[0]
          if (newest && newest.when >= startedAt) continue
          next.set(id, startedAt)
        }
        return next
      })
    } catch (error) {
      if (!alive.current || fetchSeq.current !== seq) return
      setProblem(error instanceof Error ? error.message : String(error))
    } finally {
      loadingCount.current = Math.max(0, loadingCount.current - 1)
      if (alive.current) setLoading(loadingCount.current > 0)
    }
  }, [])

  useEffect(() => {
    alive.current = true
    void fetchList()
    const stop = window.bravebot.onEvent((message: BridgeEvent) => {
      if (!alive.current || message.event !== 'schedule.finished') return
      const finished = parseScheduleFinished(message.data)
      if (!finished) return
      ended.current.add(finished.id)
      setRunningSince((old) => {
        if (!old.has(finished.id)) return old
        const next = new Map(old)
        next.delete(finished.id)
        return next
      })
      const summary = finished.lines[0] ?? `Schedule ${finished.id} finished.`
      setStatus({ tone: finished.refused ? 'error' : 'success', text: summary })
      void fetchList(false)
    })
    return () => {
      alive.current = false
      stop()
    }
  }, [fetchList])

  const mutate = async (method: 'schedule.pause' | 'schedule.resume' | 'schedule.clear', id: string, done: string) => {
    const seq = ++mutateSeq.current
    mutatingCount.current += 1
    setMutating(true)
    setProblem('')
    setStatus(null)
    try {
      const parsed = parseScheduleList(await call<unknown>(method, { id }))
      if (!alive.current || mutateSeq.current !== seq) return
      if (!parsed) {
        throw new Error('This agent answered with a schedule list this window cannot read. Rebuild or reinstall the app, then retry.')
      }
      // Invalidate any earlier in-flight list fetch so its pre-mutation snapshot cannot overwrite this result.
      fetchSeq.current += 1
      setList(parsed)
      setStatus({ tone: 'success', text: done })
    } catch (error) {
      if (!alive.current || mutateSeq.current !== seq) return
      setProblem(error instanceof Error ? error.message : String(error))
    } finally {
      mutatingCount.current = Math.max(0, mutatingCount.current - 1)
      if (alive.current) setMutating(mutatingCount.current > 0)
    }
  }

  const runNow = async (entry: ScheduleEntry) => {
    ended.current.delete(entry.id)
    setProblem('')
    setStatus(null)
    const startedAt = Math.floor(Date.now() / 1000)
    setRunningSince((old) => new Map(old).set(entry.id, startedAt))
    try {
      await call<unknown>('schedule.run', { id: entry.id })
      if (!alive.current || ended.current.has(entry.id)) return
      setStatus({ tone: 'info', text: `Started schedule ${entry.id}. Outcomes update when the run ends.` })
    } catch (error) {
      if (!alive.current) return
      setRunningSince((old) => {
        const next = new Map(old)
        next.delete(entry.id)
        return next
      })
      setProblem(error instanceof Error ? error.message : String(error))
    }
  }

  const locked = !!list && !list.writable
  const controlsBusy = mutating

  return (
    <div className="settings-body schedules" data-test="schedules">
      {(problem || status || locked) && (
        <div className="schedules-alerts">
          {problem && (
            <div className="settings-error">
              <Alert type="error" role="alert" data-test="schedules-error">{problem}</Alert>
              {!list && <Button size="small" kind="outline" isDisabled={loading} onClick={() => void fetchList()}>Retry</Button>}
            </div>
          )}
          {status && <Alert type={status.tone} size="small" role="status" data-test="schedules-status">{status.text}</Alert>}
          {locked && <Alert type="warning" role="status" data-test="schedules-locked">Nothing is being written in this session, so schedules cannot be changed.</Alert>}
        </div>
      )}
      {loading && !list && <Skeleton label="Loading schedules…" kind="rows" count={2} delayed={!showLoading} />}
      {list && (
        <SettingsGroup title="Configured schedules">
          {list.schedules.length === 0 ? (
            <div className="settings-block">
              <p className="schedules-empty" data-test="schedules-empty">
                No schedules are set. Add one with <code>bravebot schedule add</code> in a terminal or <code>/schedule add</code> in a chat.
              </p>
            </div>
          ) : (
            <ul className="schedule-rows" data-test="schedules-list">
              {list.schedules.map((entry) => {
                const isRunning = runningSince.has(entry.id)
                return (
                  <ScheduleRow
                    key={entry.id}
                    entry={entry}
                    busy={controlsBusy}
                    locked={locked}
                    running={isRunning}
                    onTogglePause={() => void mutate(
                      entry.paused ? 'schedule.resume' : 'schedule.pause',
                      entry.id,
                      entry.paused ? `Resumed schedule ${entry.id}.` : `Paused schedule ${entry.id}.`,
                    )}
                    onRunNow={() => void runNow(entry)}
                    onClearPending={() => void mutate('schedule.clear', entry.id, `Cleared the pending question for schedule ${entry.id}.`)}
                  />
                )
              })}
            </ul>
          )}
        </SettingsGroup>
      )}
      {list && (
        <div className="schedules-foot">
          <p>
            Schedules are kept in <code>{list.state}/schedules</code>, the same place <code>bravebot schedule</code> and <code>/schedule</code> read.
          </p>
          <Button size="small" kind="outline" isDisabled={loading || mutating} onClick={() => void fetchList()} data-test="schedules-refresh">
            <Icon slot="icon-before" name="refresh" />
            Refresh
          </Button>
        </div>
      )}
    </div>
  )
}

export function ScheduleRow({ entry, busy, locked, running, onTogglePause, onRunNow, onClearPending }: {
  entry: ScheduleEntry
  busy: boolean
  locked: boolean
  running: boolean
  onTogglePause: () => void
  onRunNow: () => void
  onClearPending: () => void
}): React.JSX.Element {
  const outcomesHeadingId = `schedule-outcomes-${entry.id}`

  return (
    <li className="settings-block schedule-row" data-test={`schedule-${entry.id}`}>
      <div className="schedule-head">
        <span className="schedule-id" data-test="schedule-id">#{entry.id}</span>
        <code className="schedule-cron" data-test="schedule-cron">{entry.cron}</code>
        {entry.paused ? (
          <Label mode="outline" color="neutral" data-test="schedule-status">Paused</Label>
        ) : entry.failing ? (
          <Label mode="loud" color="red" data-test="schedule-status">
            <Icon slot="icon-before" name="warning-triangle-outline" />
            Failing ({entry.consecutiveFailures} in a row)
          </Label>
        ) : (
          <Label mode="outline" color="green" data-test="schedule-status">Active</Label>
        )}
        {entry.quiet && <Label mode="outline" color="neutral" data-test="schedule-quiet">Quiet</Label>}
        <span className="schedule-actions" data-test="schedule-actions">
          <Button
            size="small"
            kind="outline"
            isDisabled={busy || locked}
            aria-label={entry.paused ? `Resume schedule ${entry.id}` : `Pause schedule ${entry.id}`}
            data-test="schedule-toggle-pause"
            onClick={onTogglePause}
          >
            {entry.paused ? 'Resume' : 'Pause'}
          </Button>
          <Button
            size="small"
            kind="outline"
            isDisabled={busy || locked || entry.paused || running}
            aria-label={`Run schedule ${entry.id} now`}
            data-test="schedule-run-now"
            onClick={onRunNow}
          >
            {running ? 'Running…' : 'Run now'}
          </Button>
        </span>
      </div>

      <dl className="schedule-record">
        <dt>Prompt</dt>
        <dd data-test="schedule-prompt">{entry.prompt}</dd>
        <dt>Directory</dt>
        <dd><code data-test="schedule-directory">{entry.directory}</code></dd>
        <dt>Mode</dt>
        <dd data-test="schedule-mode">{MODE_LABEL[entry.mode]} · {entry.scheduler}</dd>
        <dt>Delivery</dt>
        <dd data-test="schedule-destination">
          {entry.destination !== null ? <code>{entry.destination}</code> : 'None'}
        </dd>
      </dl>

      {entry.pending && entry.pending.length > 0 && (
        <div className="schedule-pending" data-test="schedule-pending">
          <div className="schedule-pending-head">
            <Icon name="warning-triangle-outline" className="schedule-pending-icon" />
            <span>Stopped at a question</span>
            <Button
              size="small"
              kind="outline"
              isDisabled={busy || locked}
              aria-label={`Clear pending question for schedule ${entry.id}`}
              data-test="schedule-clear-pending"
              onClick={onClearPending}
            >
              Clear
            </Button>
          </div>
          <pre className="schedule-pending-lines">{entry.pending.join('\n')}</pre>
        </div>
      )}

      <div className="schedule-outcomes" data-test="schedule-outcomes">
        <span id={outcomesHeadingId} className="schedule-outcomes-label">Recent runs</span>
        {entry.recent.length === 0 ? (
          <span className="schedule-outcomes-empty" data-test="schedule-outcomes-empty">No runs recorded yet.</span>
        ) : (
          <ul className="schedule-outcome-pills" aria-labelledby={outcomesHeadingId}>
            {entry.recent.map((run: ScheduleRun, index: number) => {
              const label = OUTCOME_LABEL[run.outcome]
              const statusText = run.status === null ? 'not started' : `status ${run.status}`
              const detail = `${run.whenText} · ${statusText} · ${run.durationText}`
              return (
                <li key={`${run.when}-${index}`}>
                  <span
                    className="schedule-outcome-wrap"
                    role="img"
                    tabIndex={0}
                    aria-label={`${label}: ${detail}`}
                    data-tooltip={detail}
                  >
                    <Label
                      mode={OUTCOME_MODE[run.outcome]}
                      color={OUTCOME_COLOR[run.outcome]}
                      data-test="schedule-outcome-pill"
                      data-outcome={run.outcome}
                    >
                      {label}
                    </Label>
                  </span>
                </li>
              )
            })}
          </ul>
        )}
      </div>
    </li>
  )
}
