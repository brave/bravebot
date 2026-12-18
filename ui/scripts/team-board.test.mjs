// DELEGATE-53 and WATCH-26. Drive the renderer with the wire shape pinned by
// crates/ui-bridge/tests/reporting.rs, including the case where the last update was lost.
import assert from 'node:assert/strict'
import test from 'node:test'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
function load(path) {
  const source = buildSync({
    entryPoints: [path], bundle: true, write: false, platform: 'node', format: 'cjs',
    jsx: 'automatic', external: ['electron', 'react', 'react-dom'],
  }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}
const { apply } = load('src/renderer/apply.ts')
const { TeamBoard } = load('src/renderer/components/TeamBoard.tsx')
const { createElement } = require('react')
const { renderToStaticMarkup } = require('react-dom/server')
const render = (board, active = false) => renderToStaticMarkup(createElement(TeamBoard, { board, active }))
const task = (id, waiting = null) => ({ id, delegate: waiting ? null : 'd7', elapsedMillis: waiting ? 0 : 1234, waiting })
const board = rows => ({
  groups: ['waiting', 'running', 'finished', 'failed', 'stopped'].map(status => {
    const tasks = rows[status] ?? []
    return { status, count: tasks.length, tasks }
  }),
})
const blocked = board({
  waiting: [task('next', { unfinished: ['root'], blockedBy: ['root'] }), task('free', 'slot')],
  failed: [task('root')],
})
const running = board({ running: [task('root')] })

test('status, timing and reasons are visible even when a capacity wait becomes idle', () => {
  const html = render(blocked, true)
  assert.match(html, /0 of 3 finished · 1 failed/)
  assert.match(html, /Blocked by root/)
  assert.match(html, /d7 · 1s/)
  assert.match(html, /Waiting for a slot/)
  assert.match(render(blocked), /Ready for next turn/)
  assert.match(render(running, true), /1 running/)
  assert.match(render(board({ finished: [task('done')] })), /All tasks finished/)
})

test('each task appears once, using plain IDs and driver facts alone', () => {
  const id = 'a'.repeat(64)
  const html = render(board({
    waiting: [task('join', { unfinished: ['left', 'right'], blockedBy: ['left'] }),
      task('protected', { unfinished: [], blockedBy: [] })],
    running: [task('right')], stopped: [task('left')], finished: [{ ...task(id), title: 'private title', report: 'private report' }],
  }), true)
  assert.equal(html.match(/<li>/g).length, 5)
  assert.ok(html.includes(id))
  assert.match(html, /Blocked by left · Waiting for right/)
  assert.match(html, /Stopped/)
  assert.doesNotMatch(html, /private|Waiting for a slot|All tasks finished/)
})

function session(handle) {
  let live = { handle, entries: [], turns: {}, summary: { id: handle }, todos: [], agents: [], archived: 0, running: true }
  return {
    get live() { return live },
    send(event, data) {
      apply({ event, data, session: handle }, update => { live = update(live) }, () => {}, () => {})
    },
  }
}

test('board events replace a single conversation’s view without modifying Agents or Plan', () => {
  const a = session('a'), b = session('b')
  const { agents, todos } = a.live
  a.send('board', running)
  b.send('board', running)
  a.send('board', blocked)
  assert.deepEqual(a.live.board, blocked)
  assert.equal(a.live.agents, agents)
  assert.equal(a.live.todos, todos)
  a.send('agents', { agents: [], started: 0, working: 0 })
  a.send('todos', { rows: [] })
  assert.deepEqual(a.live.board, blocked)
  a.send('board', board({}))
  assert.equal(a.live.board, undefined)
  assert.deepEqual(b.live.board, running)
})

test('the view projects only released fields and clears invalid replacements', () => {
  const s = session('s')
  const extra = structuredClone(blocked)
  extra.groups[0].tasks[0].instruction = 'private instruction'
  extra.groups[0].tasks[0].waiting.report = 'private report'
  s.send('board', extra)
  assert.deepEqual(s.live.board, blocked)
  for (const invalid of [null, {}, board({ failed: [task('bad id')] }), board({ waiting: [task('next')] }),
    board({ running: [task('root')], finished: [task('root')] }), board({ waiting: [task('x', { blockedBy: [] })] })]) {
    s.send('board', running)
    s.send('board', invalid)
    assert.equal(s.live.board, undefined)
  }
})

for (const event of ['turn.done', 'turn.error']) {
  test(event + ' discards stale running tasks and keeps settled boards across turns', () => {
    for (const snapshot of [running, blocked, board({ stopped: [task('stopped')] })]) {
      const s = session('s')
      s.send('board', snapshot)
      s.send(event, { turn: 1, prompt: 0, reply: 'ok', kind: 'cancelled', message: 'cancelled', archived: 0, contextTokens: 0 })
      s.send('turn.started', { turn: 2 })
      assert.deepEqual(s.live.board, snapshot === running ? undefined : snapshot)
    }
  })
}

const { blockedRoots, readBoard, receiveBoard, releasesWork } = load('src/renderer/team-board.ts')
const view = (rows, sequence = 1, extra = {}) =>
  ({ ...rows, boardId: 'current', sequence, target: 4, swarm: true, controls: true, limit: 8, ...extra })

test('an ordered removal prevents a late snapshot resurrecting the previous board', () => {
  const a = session('a'), b = session('b')
  a.send('board', view(running, 3))
  a.send('board', view(blocked, 4, { boardId: 'next' }))
  a.send('board', view(running, 3))
  assert.equal(a.live.board.boardId, 'next')
  a.send('board', { sequence: 5, groups: [] })
  a.send('board', view(blocked, 4))
  assert.equal(a.live.board, undefined)
  b.send('board', view(running))
  assert.equal(b.live.board.sequence, 1)
  b.send('turn.error', { turn: 1, kind: 'cancelled', message: 'Stopped', archived: 0 })
  assert.equal(b.live.boardStale, true)
  assert.equal(receiveBoard(b.live, view(blocked, 2)).boardStale, false)
})

test('restore and holds retain a positive target only for the same board', () => {
  const restored = { board: readBoard(view(blocked, 1, { target: 64 })) }
  const held = receiveBoard(restored, view(blocked, 2, { target: 0 }))
  assert.equal(held.boardPositiveTarget, 64)
  assert.equal(receiveBoard(held, view(blocked, 3, { target: 0, boardId: 'new' })).boardPositiveTarget, undefined)
  assert.equal(readBoard(view(blocked, 1, { target: 65 })).controls, undefined)
  assert.equal(readBoard(view(blocked, 1, { swarm: false })).controls, false)
  assert.match(render(held.board), /New starts on hold/)
  for (const [active, target, expected] of [[true, 64, false], [false, 0, false], [false, 1, true]]) {
    assert.equal(releasesWork(held.board, active, target), expected)
  }
})

test('protected work is never assumed runnable, missing timings and prior outcomes survive reopen', () => {
  const restored = readBoard(view(board({
    waiting: [{ ...task('gated', { unfinished: [], blockedBy: [] }), dependencies: ['done'], requiresAcceptance: true }],
    finished: [{ ...task('done'), timingAvailable: false, delegate: null, previous: ['failed', 'stopped'] }],
  })))
  const html = render(restored)
  assert.match(html, /Requires acceptance/)
  assert.match(html, /Earlier attempts · failed, stopped/)
  assert.match(html, /Time unavailable/)
  assert.doesNotMatch(html, /1s|Ready for next turn/)
  assert.equal(releasesWork(restored, false, 64), false)
})

test('a 64-task branching graph reaches each blocked root once, with all direct edges preserved', () => {
  const waiting = []
  for (let i = 2; i < 64; i++) {
    const parents = ['t' + (i - 2), 't' + (i - 1)]
    waiting.push({ ...task('t' + i, { unfinished: parents, blockedBy: parents }), dependencies: parents })
  }
  const graph = readBoard(view(board({ waiting, failed: [task('t0')], stopped: [task('t1')] })))
  assert.deepEqual(blockedRoots(graph, waiting.at(-1)).sort(), ['t0', 't1'])
  assert.deepEqual(graph.groups[0].tasks.at(-1).dependencies, ['t61', 't62'])
  assert.equal(readBoard(board({ waiting, failed: [task('t0'), task('t1'), task('extra')] })), undefined)
})

test('live and restored board actions remain distinct from identical typed prompts', () => {
  const { fromSaid } = load('src/renderer/transcript.ts')
  const boardAction = { kind: 'board_action', action: 'release', text: 'Resumed ready tasks' }
  const s = session('a')
  s.send('turn.started', { turn: 1, boardAction })
  assert.equal(s.live.entries[0].kind, 'board-action')
  assert.equal(s.live.entries[0].text, boardAction.text)
  assert.equal(s.live.entries.some(entry => entry.kind === 'user'), false)
  const [activity, typed] = fromSaid([boardAction, { kind: 'user', prompt: 2, text: boardAction.text }])
  assert.equal(activity.kind, 'board-action')
  assert.equal(typed.kind, 'user')
  assert.equal(typed.prompt, 2)
})

test('a matching read clears stale state without losing selection or resetting elapsed time', () => {
  const live = { board: view(running), boardStale: true, boardReceivedAt: 5 }
  const fresh = receiveBoard(live, view(running))
  assert.equal(fresh.boardStale, false)
  assert.equal(fresh.board, live.board)
  assert.equal(fresh.boardReceivedAt, 5)
  assert.equal(receiveBoard(fresh, view(running)), fresh)
})

test('drafts wait while a board action is starting', () => {
  const { canSend } = load('src/renderer/can-send.ts')
  const idle = { running: false, askingTrust: null }
  assert.equal(canSend({ ...idle, boardStarting: true }, true, 'draft'), false)
  assert.equal(canSend(idle, true, 'draft'), true)
})

test('team board requests are identified by the bridge on each turn, without matching user text', () => {
  const s = session('a')
  const tool = { call: 42, verb: 'Team board', why: 'Check progress', note: null, changes: [], failed: false }
  s.send('tool.started', tool)
  assert.ok(!s.live.boardUsed)
  s.send('tool.started', { ...tool, call: 43, boardOperation: 'status' })
  assert.ok(s.live.boardUsed)
  assert.equal(s.live.board, undefined)
  s.send('turn.started', { turn: 2 })
  assert.equal(s.live.boardUsed, false)
  s.send('tool.finished', { ...tool, boardOperation: 'status', note: 'No team board yet' })
  assert.ok(s.live.boardUsed)
  assert.ok(!session('b').live.boardUsed)
})

test('only adjacent same-operation board refusals collapse and details retain every explanation', () => {
  const { groupBoardCalls, BoardNotice } = load('src/renderer/components/BoardNotice.tsx')
  const attempt = (id, extra = {}) => ({
    kind: 'tool', id, landing: null,
    activity: { boardOperation: 'emptyAppend', why: 'Check ' + id, note: 'No tasks <added>', failed: true, changes: [], ...extra },
  })
  const one = attempt('1'), two = attempt('2')
  const groups = groupBoardCalls([one, two, attempt('3', { boardOperation: 'status' }),
    attempt('4', { boardOperation: undefined }), { ...one, landing: 'quarantined' }, attempt('5', { note: null }),
    attempt('6', { untrusted: true }), attempt('7', { failed: false }), attempt('8')])
  assert.deepEqual(groups.map(g => g.kind), ['refusals', 'refusals', 'one', 'one', 'one', 'one', 'one', 'refusals'])
  assert.deepEqual(groups[0].entries, [one, two])
  const html = renderToStaticMarkup(createElement(BoardNotice, { entries: groups[0].entries }))
  assert.match(html, /2 attempts/)
  assert.match(html, /Check 1/)
  assert.match(html, /Check 2/)
  assert.match(html, /No tasks &lt;added&gt;/)
})
