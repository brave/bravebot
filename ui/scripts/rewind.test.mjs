import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { buildSync } from 'esbuild'
const require = createRequire(import.meta.url)
function load(path) {
  const source = buildSync({ entryPoints: [path], bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}
const { planRewind, gapWarning, pointForPrompt, undoRow, RequestFailed, rewindFailure, rewoundLive } = load('src/renderer/rewind.ts')
const t = load('src/renderer/transcript.ts')
const { CONTEXT, NOTHING_OPEN, isEnabled, parseWindowState, command } = load('src/shared/commands.ts')

const points = [
  { steps: 1, turn: 4, prompt: 3, text: 'fourth', paths: ['src/a.rs', 'src/b.rs'], gaps: [] },
  { steps: 2, turn: 3, prompt: 2, text: 'third', paths: ['src/b.rs', 'README.md'], gaps: ['command'] },
  { steps: 3, turn: 2, prompt: null, text: 'second', paths: ['src/c.rs'], gaps: ['hook', 'command'] },
]

test('a rewind names every file the turns it undoes wrote, each once, and none it leaves alone', () => {
  assert.deepEqual(planRewind(points, 1), { steps: 1, turn: 4, paths: ['src/a.rs', 'src/b.rs'], warnings: [] })
  const two = planRewind(points, 2)
  assert.equal(two.turn, 3)
  assert.deepEqual(two.paths, ['src/a.rs', 'src/b.rs', 'README.md'])
  assert.ok(!two.paths.includes('src/c.rs'), 'a turn further back than the rewind keeps its files')
  assert.deepEqual(planRewind(points, 3).paths, ['src/a.rs', 'src/b.rs', 'README.md', 'src/c.rs'])
  assert.equal(planRewind(points, 4), null, 'no point that far back')
  assert.equal(planRewind([], 1), null)
})

test('coverage gaps are said once each, in plain words, and an unrecognised one still warns', () => {
  assert.deepEqual(planRewind(points, 3).warnings, [
    'Commands that ran may have changed files that won’t be restored.',
    'Hooks that ran may have changed files that won’t be restored.',
  ])
  for (const gap of ['command', 'hook', 'scratch', 'language-server', 'desktop', 'backup-unavailable', 'unknown']) {
    assert.match(gapWarning(gap), /restored\.$/, gap)
    assert.doesNotMatch(gapWarning(gap), /\u2014/, 'no em-dash')
  }
  assert.equal(gapWarning('desktop') === gapWarning('unknown'), false)
  assert.equal(gapWarning('a-gap-from-a-newer-agent'), gapWarning('unknown'))
  assert.equal(gapWarning('toString'), gapWarning('unknown'), 'a prototype key is not a gap')
})

test('only a prompt whose turn a point undoes is offered the rewind, matched on its ordinal', () => {
  assert.equal(pointForPrompt(points, 3).steps, 1)
  assert.equal(pointForPrompt(points, 2).steps, 2)
  assert.equal(pointForPrompt(points, 0), null, 'older than every point')
  assert.equal(pointForPrompt(points, undefined), null, 'a prompt not yet numbered')
  // The third point's prompt has left the conversation, so no row can claim it.
  assert.equal(pointForPrompt(points, null), null)
})

test('the right-click menu holds a rewind only on a rewindable prompt, greyed while a turn runs', () => {
  const ids = (target) => CONTEXT[target].map((item) => item.id)
  assert.ok(ids('entry-user-rewindable').includes('context.entry.rewind'))
  assert.ok(!ids('entry-user').includes('context.entry.rewind'))
  assert.ok(!ids('entry').includes('context.entry.rewind'))
  const rewind = CONTEXT['entry-user-rewindable'].find((item) => item.id === 'context.entry.rewind')
  const idle = { ...NOTHING_OPEN, hasSession: true, canRewind: true }
  assert.equal(isEnabled(rewind.requires, idle), true)
  assert.equal(isEnabled(rewind.requires, { ...idle, running: true, canRewind: false }), false)
  assert.equal(command('turn.rewind').accelerator, undefined, 'Cmd+Z stays with text editing')
  assert.equal(isEnabled(command('turn.rewind').requires, NOTHING_OPEN), false)
  assert.equal(parseWindowState({ ...idle, canRewind: undefined }), null, 'a state that leaves it out enables nothing')
  assert.equal(parseWindowState(idle).canRewind, true)
})

test('Undo turn sits on the latest turn’s footer only while the newest point is that turn’s', () => {
  const live = [t.userSaid('first'), t.replied('one', 3), t.userSaid('second'), t.replied('two', 4)]
  assert.equal(undoRow(live, points), live[3].id)
  assert.equal(undoRow(live, points.slice(1)), null, 'the newest point is an older turn')
  assert.equal(undoRow(live, []), null)
  const failed = [...live, t.userSaid('third'), { ...t.errored('chat: broke'), turn: 5 }]
  assert.equal(undoRow(failed, [{ ...points[0], turn: 5, prompt: 4 }]), failed.at(-1).id)
  assert.equal(undoRow(failed, points), null, 'the failed turn left no point of its own')
  // A saved conversation draws replies with no turn numbers, so the prompt above decides.
  const saved = t.fromSaid([
    { kind: 'user', text: 'third', prompt: 2 }, { kind: 'assistant', text: 'three' },
    { kind: 'user', text: 'fourth', prompt: 3 }, { kind: 'assistant', text: 'four' },
  ])
  assert.equal(undoRow(saved, points), saved[3].id)
  assert.equal(undoRow(saved.slice(0, 2), points), null)
  assert.equal(undoRow(saved, [{ ...points[0], prompt: null }]), null)
})

test('a rewind refused because a turn is running says nothing was undone, and any other failure says what happened', () => {
  assert.equal(
    rewindFailure(new RequestFailed('turn_in_flight', 'a turn is running')),
    'A turn started, so nothing was undone. Try again once it finishes.',
  )
  assert.equal(
    rewindFailure(new RequestFailed('bad_request', 'This session can go back 2 turns at most.')),
    'Error: bad_request: This session can go back 2 turns at most.',
  )
  assert.equal(
    rewindFailure(new RequestFailed('bad_request', 'the words turn_in_flight appear here')),
    'Error: bad_request: the words turn_in_flight appear here',
    'the code decides, not a substring of the message',
  )
})

// MSG-11: a resumed transcript draws a message between sessions from the tagged fields, and the
// words it carries are searchable; a message whose words were kept from the planner has none.
test('a session message is drawn from its fields, and a withheld one has no words to search', () => {
  const shown = t.fromSaid([
    { kind: 'session_message', direction: 'from', heading: 'message from session 11111111 (planner) · (T,pub)', kept: null, session: '11111111-aaaa', name: 'planner', label: '(T,pub)', text: 'run the suite' },
    { kind: 'session_message', direction: 'to', heading: 'message to session 22222222 (worker) · (T,pub)', kept: 'kept', session: '22222222-bbbb', name: 'worker', label: '(T,pub)', text: null },
  ])
  assert.equal(shown.length, 2)
  assert.equal(shown[0].kind, 'session-message')
  assert.equal(shown[0].direction, 'from')
  assert.equal(shown[0].text, 'run the suite')
  assert.equal(shown[0].heading, 'message from session 11111111 (planner) · (T,pub)')
  assert.equal(shown[1].kept, 'kept')
  assert.equal(shown[1].kind, 'session-message')
  assert.equal(shown[1].text, null)
  assert.equal(t.searchableText(shown[0]), 'planner run the suite')
  assert.equal(t.searchableText(shown[1]), 'worker ')
})

test('a rewind puts back what the conversation has met, either way, and holds a queue it found', () => {
  const rewound = (context) => ({
    turn: 2, text: 'second', refused: [], gaps: [], said: [], context, contextTokens: 40, archived: 0,
    todos: {}, trust: { rules: null }, rewind: [],
  })
  const old = {
    handle: 's1', entries: [], turns: { 1: {}, 2: {}, 3: {} }, todos: [], running: false, context: 'untrusted',
    board: { groups: [{ status: 'finished', count: 1, tasks: [{ id: 'undone' }] }] }, boardReceivedAt: 15,
    awaitingOrdinal: 4, focus: 'x', queued: [{ text: 'next' }], queuePaused: false, bot: { grounded: true },
  }
  const back = rewoundLive(old, rewound('trusted'))
  assert.equal(back.board, undefined, 'the undone board is no longer a view of this conversation')
  assert.equal(back.boardReceivedAt, undefined)
  assert.equal(back.context, 'trusted', 'the untrusted turns were undone')
  assert.equal(rewoundLive({ ...old, context: 'trusted' }, rewound('untrusted')).context, 'untrusted', 'what it met before stays met')
  assert.deepEqual(Object.keys(back.turns), ['1'])
  assert.equal(back.queuePaused, true)
  assert.equal(back.bot.grounded, false)
  assert.equal(back.awaitingOrdinal, null)
  assert.equal(back.contextTokens, 40)
})

// MODE-5: the bypass notice is the window's, not the conversation's, so a rewind to before anything was said keeps it
// over the composer while bypass holds. The rejected fault is a rewind that redraws the entries from what was said alone.
test('a rewind to an empty conversation keeps the bypass notice while bypass holds, and only then', () => {
  const notice = { kind: 'narration', id: 'n1', text: 'Bypass is on with auto-vetting.', modeNotice: true }
  const old = (permissionMode) => ({
    handle: 's1', permissionMode, bypassNotice: permissionMode === 'bypass' ? notice : null,
    entries: [notice, { kind: 'user', id: 'u1', text: 'first' }], turns: { 1: {} }, todos: [], running: false,
    context: 'untrusted', awaitingOrdinal: null, focus: null, queued: [], queuePaused: false, bot: null,
  })
  const rewound = (said, turn = 1) => ({ turn, text: 'first', refused: [], gaps: [], said, context: 'untrusted', contextTokens: 0, archived: 0, todos: {}, trust: { rules: null }, rewind: [] })
  assert.deepEqual(rewoundLive(old('bypass'), rewound([])).entries, [notice], 'the notice stands over the fresh composer')
  assert.deepEqual(rewoundLive(old('ask'), rewound([])).entries, [], 'a notice of a mode left is not brought back')
  const kept = rewoundLive(old('bypass'), rewound([{ kind: 'user', text: 'kept' }])).entries
  assert.equal(kept.some((entry) => entry.modeNotice), false, 'a conversation with something said is redrawn from it alone')
  // Two turns undone one at a time: the first redraws the entries without the notice, and the second
  // still puts it back. The rejected fault reads the notice from entries an earlier rewind redrew.
  const once = rewoundLive({ ...old('bypass'), turns: { 1: {}, 2: {} } }, rewound([{ kind: 'user', text: 'first' }], 2))
  assert.equal(once.entries.some((entry) => entry.modeNotice), false, 'one turn left is redrawn from what was said')
  assert.deepEqual(rewoundLive(once, rewound([])).entries, [notice], 'the second rewind to nothing said puts the notice back')
})

// MODE-5: the window holds the notice of the step into bypass apart from the entries, and lets it go on leaving bypass
// or on a step into bypass that said nothing, so a rewind never brings back a warning that no longer stands.
test('a mode answer holds the notice of the step into bypass that stands, and only that one', () => {
  const { modeAnswered } = load('src/renderer/apply.ts')
  const live = { handle: 's1', permissionMode: 'auto', bypassReachable: true, entries: [], bypassNotice: null }
  const entered = modeAnswered(live, { permissionMode: 'bypass', bypassReachable: true, notice: 'Bypass is on with auto-vetting.' })
  assert.equal(entered.bypassNotice, entered.entries.at(-1), 'the notice held is the line the step added')
  const left = modeAnswered(entered, { permissionMode: 'ask', bypassReachable: true })
  assert.equal(left.bypassNotice, null, 'leaving bypass lets it go')
  assert.equal(modeAnswered(left, { permissionMode: 'bypass', bypassReachable: true }).bypassNotice, null, 'a quiet step into bypass holds no earlier notice')
})
