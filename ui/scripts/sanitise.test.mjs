// What the main process forwards to the agent from a window's request.
//
// `turn.send` lists are admitted to the planner as trusted input. `attachments` and `images` are
// read as bytes and sent as the person's own, and `attachments` may name any file on the disk, so
// a window able to name either could have any picture on the machine read and shown to the
// model. Only this process composes them.
import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const source = buildSync({ entryPoints: ['src/main/sanitise.ts'], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
const module = { exports: {} }
const electron = { app: { getPath: () => '/nonexistent', getAppPath: () => process.cwd(), isPackaged: false } }
new Function('require', 'module', 'exports', source)(id => id === 'electron' ? electron : require(id), module, module.exports)
const { sanitised } = module.exports

const picture = { media: 'image/png', data: 'iVBORw0KGgo=' }

test('a window’s turn reaches the agent with no picture and no path it named', () => {
  const forwarded = sanitised('turn.send', {
    session: 's1',
    prompt: 'look',
    model: 'm',
    images: [picture],
    attachments: [],
    dropped: ['/etc/hosts'],
    files: ['secret.md'],
    recall: false,
    definition: 'someone-else',
  })

  assert.deepEqual(forwarded, { session: 's1', prompt: 'look', model: 'm', files: [] })
})

// MEMORY-14: a summon names a definition for one turn, which only the main process may do.
test('a window’s turn reaches the agent addressed to no definition it named for that turn', () => {
  const forwarded = sanitised('turn.send', { session: 's1', prompt: 'look', address: 'someone-else' })

  assert.deepEqual(forwarded, { session: 's1', prompt: 'look', files: [] })
})

// ADDRESS-3: a definition picked from the `@` list goes on `bravebot:definitions:address`, so a
// window that names one on `turn.send` itself, beside a bot's standing definition, still sends neither.
test('a window’s turn reaches the agent addressed to no definition it picked, beside no definition standing', () => {
  const forwarded = sanitised('turn.send', { session: 's1', prompt: 'look', address: 'lantern', definition: 'ada', messageId: 'm-1' })

  assert.deepEqual(forwarded, { session: 's1', prompt: 'look', messageId: 'm-1', files: [] })
})

// RPCVIEW-10: the agent refuses a send without the id the window gave it.
test('a window’s turn reaches the agent with the message id it gave', () => {
  const forwarded = sanitised('turn.send', { session: 's1', prompt: 'look', messageId: 'm-1' })

  assert.equal(forwarded.messageId, 'm-1')
})

// ADDRESS-3: a chat's agent is picked by name, and without a `name` the bridge only reads.
test('a session.agent request forwards the session and the name and nothing else', () => {
  const extra = { definition: 'ada', address: 'lantern', source: 'bot', fixed: false, directory: '/etc', files: ['x'] }

  assert.deepEqual(sanitised('session.agent', { session: 's1', name: 'lantern', ...extra }), { session: 's1', name: 'lantern' })
  assert.deepEqual(sanitised('session.agent', { session: 's1', name: null, ...extra }), { session: 's1', name: null }, 'null drops the pick')
  assert.deepEqual(Object.keys(sanitised('session.agent', { session: 's1', ...extra })), ['session'], 'a read carries no name at all')
})

test('a window naming a path where an attachment id goes sends nothing', () => {
  assert.throws(() => sanitised('turn.send', { session: 's1', prompt: 'look', attachments: ['/Users/me/Pictures/private.png'] }))
})

test('a manifest run forwards a task, a model and text-file markers, and no file or picture the window named', () => {
  const forwarded = sanitised('manifest.run', {
    session: 's1',
    task: 'plan [File #1]',
    model: 'm',
    images: [picture],
    attachments: ['/Users/me/Pictures/private.png'],
    dropped: ['/etc/hosts'],
    files: ['secret.md', { marker: '[File #1]', name: 'notes.md', path: '/etc/hosts' }],
  })

  assert.deepEqual(forwarded, { session: 's1', task: 'plan [File #1]', model: 'm', files: [{ marker: '[File #1]', name: 'notes.md' }] })
})

test("a manifest run forwards the drops' markers as words, and nothing else under that name", () => {
  const forwarded = sanitised('manifest.run', { session: 's1', task: 'plan [Image #1]', markers: ['[Image #1]', { path: '/etc/hosts' }] })

  assert.deepEqual(forwarded.markers, ['[Image #1]'])
})

test('a session list is always the whole one, whatever directory the window put in it', () => {
  const forwarded = sanitised('session.list', { directory: '/Users/me/my app', other: 1 })

  assert.equal('directory' in forwarded, false, 'the window does not choose which store is read')
  assert.deepEqual(forwarded, { other: 1 })
  assert.deepEqual(sanitised('session.list', undefined), {})
})

test('a spend report forwards the folder and the days, and nothing else', () => {
  assert.deepEqual(
    sanitised('session.stats', { directory: '/Users/me/app', days: 7, session: 's1', directories: ['/etc'] }),
    { directory: '/Users/me/app', days: 7 },
  )
  assert.deepEqual(JSON.parse(JSON.stringify(sanitised('session.stats', undefined))), {})
})

test('a new session opens no folder beside its project that the window named', () => {
  const forwarded = sanitised('session.new', { directory: '/Users/me/app', directories: ['/Users/me/.ssh'] })

  assert.deepEqual(forwarded, { directory: '/Users/me/app' }, 'a folder beside the project comes from the main process picker alone')
})

test('a folder list and a folder close forward the session and the folder, and nothing else', () => {
  assert.deepEqual(sanitised('session.folders.list', { session: 's1', path: '/x' }), { session: 's1' })
  assert.deepEqual(
    sanitised('session.folders.close', { session: 's1', path: '/Users/me/docs', trusted: true, directories: ['/etc'] }),
    { session: 's1', path: '/Users/me/docs' },
  )
})

test('a schedule line forwards its argument with the names and markers, and no file or grant under any key', () => {
  const forwarded = sanitised('schedule.command', {
    session: 's1',
    argument: 'add --cron "0 9 * * *" --prompt "look at [Image #1] and [Image #2]"',
    files: [{ marker: '[Image #1]', name: 'shot.png', path: '/Users/me/.ssh/id_rsa', grant: 'g-1' }],
    pictures: ['[Image #2]'],
    drops: [{ marker: '[Image #1]', grant: 'g-1' }],
    pastes: [{ marker: '[Image #2]', grant: 'p-1' }],
    dropped: ['/Users/me/.ssh/id_rsa'],
    images: [picture],
    attachments: ['a-1'],
  })
  assert.deepEqual(forwarded, {
    session: 's1',
    argument: 'add --cron "0 9 * * *" --prompt "look at [Image #1] and [Image #2]"',
    files: [{ marker: '[Image #1]', name: 'shot.png' }],
    pictures: ['[Image #2]'],
  })
})

test('a loop line forwards its argument with the names and markers, and no file or grant under any key', () => {
  const forwarded = sanitised('loop.command', {
    session: 's1',
    argument: '5m look at [Image #1] and [Image #2]',
    files: [{ marker: '[Image #1]', name: 'shot.png', path: '/Users/me/.ssh/id_rsa', grant: 'g-1' }],
    pictures: ['[Image #2]'],
    drops: [{ marker: '[Image #1]', grant: 'g-1' }],
    pastes: [{ marker: '[Image #2]', grant: 'p-1' }],
    dropped: ['/Users/me/.ssh/id_rsa'],
    images: [picture],
    attachments: ['a-1'],
    recall: true,
  })
  assert.deepEqual(forwarded, {
    session: 's1',
    argument: '5m look at [Image #1] and [Image #2]',
    files: [{ marker: '[Image #1]', name: 'shot.png' }],
    pictures: ['[Image #2]'],
  })
})

test('a loop list forwards the session and nothing else', () => {
  assert.deepEqual(sanitised('loops.list', { session: 's1', held: ['s2'], now: 5 }), { session: 's1' })
})

test('the sessions a window says have a queue are a list of strings or nothing', () => {
  const { heldSessions } = module.exports
  assert.deepEqual(heldSessions(['s1', 's2']), ['s1', 's2'])
  assert.deepEqual(heldSessions([]), [])
  assert.equal(heldSessions('s1'), null)
  assert.equal(heldSessions(['s1', 2]), null)
  assert.equal(heldSessions(null), null)
  assert.equal(heldSessions(Array.from({ length: 1000 }, (_, at) => `s${at}`)).length, 256)
})

test('board controls forward only the fields each operation uses', () => {
  const session = 's1', preview = 'p1', model = 'chosen'
  const ref = { session, boardId: 'current', sequence: 3 }
  const args = { ...ref, preview, model, id: 'root', target: 2, enabled: true, runReady: true, settings: '/local' }
  assert.deepEqual(sanitised('settings.swarm.set', args), { session, enabled: true })
  assert.deepEqual(sanitised('board.get', args), { session })
  assert.deepEqual(sanitised('board.setTarget', args), { ...ref, target: 2, runReady: true, model })
  assert.deepEqual(sanitised('board.setTarget', { ...args, runReady: false }), { ...ref, target: 2, runReady: false })
  assert.deepEqual(sanitised('board.previewRetry', args), { ...ref, id: 'root' })
  assert.deepEqual(sanitised('board.confirmRetry', args), { session, preview, model })
  assert.deepEqual(sanitised('board.confirmRetry', { ...args, model: {} }), { session, preview })
  assert.deepEqual(sanitised('board.cancelRetry', args), { session, preview })
})
