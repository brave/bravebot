import type { BoardSnapshot, BoardStatus, BoardTask } from '../shared/protocol'
import type { Live } from './live'

const statuses = new Set<BoardStatus>(['waiting', 'running', 'finished', 'failed', 'stopped'])
const taskId = (id: unknown): id is string => typeof id === 'string' && /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(id)

/** Project the bridge event onto the fields released for display. A malformed or empty
 * replacement clears the old view, so a previous team's work cannot linger on screen. */
export function readBoard(data?: BoardSnapshot | null): BoardSnapshot | undefined {
  if (!Array.isArray(data?.groups) || data.groups.length !== statuses.size) return
  const remaining = new Set(statuses)
  const ids = new Set<string>()
  const groups: BoardSnapshot['groups'] = []
  for (const group of data.groups) {
    if (!remaining.delete(group?.status) || !Array.isArray(group.tasks) ||
        group.count !== group.tasks.length || ids.size + group.count > 64) return
    const tasks: BoardTask[] = []
    for (const task of group.tasks) {
      if (!taskId(task?.id) || ids.has(task.id)) return
      ids.add(task.id)
      const { id, delegate, elapsedMillis, waiting, dependencies, previous } = task
      if (delegate !== null && (typeof delegate !== 'string' || !/^d\d+(?:\.\d+)*$/.test(delegate))) return
      if (!Number.isSafeInteger(elapsedMillis) || elapsedMillis < 0) return
      if ((group.status === 'waiting') !== (waiting !== null)) return
      const row: BoardTask = { id, delegate, elapsedMillis, waiting }
      if (waiting !== null && waiting !== 'slot') {
        if (!Array.isArray(waiting?.unfinished) || !waiting.unfinished.every(taskId) ||
            !Array.isArray(waiting.blockedBy) || !waiting.blockedBy.every(taskId)) return
        row.waiting = { unfinished: waiting.unfinished, blockedBy: waiting.blockedBy }
      }
      if (Array.isArray(dependencies) && dependencies.every(taskId)) row.dependencies = [...new Set<string>(dependencies)]
      if (Array.isArray(previous) && previous.length < 64 && previous.every(s => s === 'failed' || s === 'stopped')) row.previous = previous
      if (typeof task.retryEligible === 'boolean') row.retryEligible = task.retryEligible
      if (typeof task.requiresAcceptance === 'boolean') row.requiresAcceptance = task.requiresAcceptance
      if (typeof task.timingAvailable === 'boolean') row.timingAvailable = task.timingAvailable
      tasks.push(row)
    }
    groups.push({ status: group.status, count: tasks.length, tasks })
  }
  if (!ids.size) return
  const { boardId, sequence, target, limit, swarm, controls } = data
  if (typeof boardId !== 'string' || !boardId || typeof sequence !== 'number' || !Number.isSafeInteger(sequence) || sequence < 0 ||
      typeof target !== 'number' || !Number.isInteger(target) || target < 0 || target > 64 || typeof swarm !== 'boolean') return { groups }
  return { groups, boardId, sequence, target, swarm, controls: swarm && controls === true,
    limit: typeof limit === 'number' && Number.isSafeInteger(limit) && limit > 0 ? limit : undefined }
}

/** Sequences belong to the open session, including across board replacements. */
export function receiveBoard(live: Live, data: BoardSnapshot | null): Live {
  const last = live.boardSequence ?? live.board?.sequence
  const sequence = Number.isSafeInteger(data?.sequence) ? data?.sequence : undefined
  if (last !== undefined && sequence !== undefined && sequence < last) return live
  // A read can arrive after the matching pushed event. Keep the original receipt
  // time and selection identity, even when clearing an earlier stale warning.
  if (data?.boardId && sequence !== undefined && live.board?.boardId === data.boardId && live.board.sequence === sequence) {
    return live.boardStale ? { ...live, boardStale: false } : live
  }
  const board = readBoard(data)
  const previous = board?.boardId && board.boardId === live.board?.boardId
    ? live.board.target || live.boardPositiveTarget : undefined
  return { ...live, board, boardSupported: live.boardSupported || !!board?.boardId, boardPositiveTarget: board?.target || previous,
    boardSequence: sequence ?? last, boardReceivedAt: performance.now(), boardStale: false }
}

/** An older bridge cannot be queried for a missed final update. */
export function endBoardTurn(board?: BoardSnapshot) {
  if (!board?.groups.some(group => group.status === 'running' && group.count > 0)) return { board, boardStale: false }
  return board.boardId ? { board, boardStale: true } : { board: undefined, boardStale: false }
}

export function releasesWork(board: BoardSnapshot, active: boolean, target: number): boolean {
  return !active && target > 0 && board.groups.some(group => group.tasks.some(task => task.waiting === 'slot'))
}

/** Walk each blocked edge at most once. Expanding a task exposes its immediate links,
 * even if a diamond has exponentially many possible routes to a failed prerequisite. */
export function blockedRoots(board: BoardSnapshot, task: BoardTask): string[] {
  const rows = new Map(board.groups.flatMap(group => group.tasks.map(item => [item.id, { item, status: group.status }] as const)))
  const pending = new Set<string>([task.id])
  const roots: string[] = []
  for (const id of pending) {
    const row = rows.get(id)
    if (row?.status === 'failed' || row?.status === 'stopped') roots.push(id)
    const wait = row?.item.waiting
    if (wait && wait !== 'slot') for (const parent of wait.blockedBy) pending.add(parent)
  }
  return roots
}
