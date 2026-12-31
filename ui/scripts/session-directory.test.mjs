// Which folder a window may open a session in.
//
// A session's directory becomes the root the confined file helper is pinned to, so the property
// is about where the folder came from and not about the shape of the string: `isProjectPath`
// accepts every absolute path on the account. The faults rejected here are the shape check
// standing in for it, and a folder the window itself put on the recents list counting as offered.
import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { buildSync } from 'esbuild'
import { readFileSync } from 'node:fs'
import { allowedMethods } from './allow-list.mjs'

const require = createRequire(import.meta.url)

function load(showOpenDialog) {
  const source = buildSync({
    stdin: { contents: "export * from './src/main/opened'\n", resolveDir: process.cwd(), loader: 'ts' },
    bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'],
  }).outputFiles[0].text
  const electron = { dialog: { showOpenDialog } }
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(id => id === 'electron' ? electron : require(id), module, module.exports)
  return module.exports
}

test('a window may open a session only in a folder it was handed', async () => {
  const picked = '/work/picked'
  const listed = '/work/listed'
  const composed = '/home/someone/.ssh'
  const main = load(async () => ({ canceled: false, filePaths: [picked] }))
  // Absolute and NUL-free, so the shape cannot tell any of them from the others.
  for (const directory of [picked, listed, composed]) assert.equal(main.mayOpenSessionIn(directory), false)

  await main.chooseDirectory({})
  main.offerDirectories([listed, 'relative/path', 42, `/with\0nul`])
  assert.equal(main.mayOpenSessionIn(picked), true)
  assert.equal(main.mayOpenSessionIn(listed), true)
  assert.equal(main.mayOpenSessionIn(composed), false, 'handing over two folders says nothing about a third')
  assert.equal(main.mayOpenSessionIn('relative/path'), false)
  assert.equal(main.mayOpenSessionIn('/with\0nul'), false)
  assert.equal(main.mayOpenSessionIn(undefined), false)
})

test('offering a folder does not make it one a bot may be pinned to', () => {
  const main = load(async () => ({ canceled: true, filePaths: [] }))
  main.offerDirectories(['/work/listed'])
  assert.equal(main.mayOpenSessionIn('/work/listed'), true)
  assert.equal(main.isOpenedDirectory('/work/listed'), false)
})

test('the request handler makes a bot home again for session.new and session.open, before forwarding them', () => {
  const index = readFileSync('src/main/index.ts', 'utf8')
  const home = readFileSync('src/main/session-home.ts', 'utf8')
  // The handler is registered with the constant, so the wire value is not in this file.
  const from = index.indexOf('ipcMain.handle(REQUEST_CHANNEL')
  const exportAt = index.indexOf("ipcMain.handle('bravebot:export'")
  const handler = index.slice(from, exportAt === -1 ? index.length : exportAt)
  const call = handler.indexOf('forwardPreparedSession(method, params')
  assert.ok(call > 0, 'a saved conversation reopened in a deleted home has the folder back before it opens')
  assert.match(handler.slice(0, call), /method === 'session\.new' \|\| method === 'session\.open'/)
  assert.ok(call < handler.indexOf('bridge.request'), 'and nothing in the handler forwards a session before that call')
  const prepare = home.indexOf('ensureBotHome')
  const forward = home.indexOf('services.request')
  assert.ok(prepare > 0 && forward > prepare, 'and the folder is made before the request is forwarded')
})

test('session.new and session.open are not sent when the bot home cannot be made', async () => {
  const source = buildSync({
    stdin: { contents: "export { forwardPreparedSession } from './src/main/session-home'\n", resolveDir: process.cwd(), loader: 'ts' },
    bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'],
  }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  const { forwardPreparedSession } = module.exports
  const bots = async () => [{ slug: 'ada', name: 'Ada', home: '/homes/ada' }]
  for (const method of ['session.new', 'session.open']) {
    const sent = []
    const answer = await forwardPreparedSession(method, { directory: '/homes/ada' }, {
      bots,
      ensureBotHome: async () => false,
      request: async (next, params) => { sent.push([next, params]); return { session: 'made' } },
    })
    assert.equal(answer.error?.code, 'bad_request')
    assert.match(answer.error.message, /could not make the folder for Ada/)
    assert.deepEqual(sent, [], method)
  }
  const sent = []
  const made = await forwardPreparedSession('session.open', { directory: '/homes/ada' }, {
    bots,
    ensureBotHome: async () => true,
    request: async (next, params) => { sent.push([next, params]); return { session: 'made' } },
  })
  assert.deepEqual(sent, [['session.open', { directory: '/homes/ada' }]])
  assert.equal(made.ok.session, 'made')
  const project = []
  await forwardPreparedSession('session.new', { directory: '/work/project' }, {
    bots,
    ensureBotHome: async () => false,
    request: async (next, params) => { project.push(next); return {} },
  })
  assert.deepEqual(project, ['session.new'])
})

const GATE_ARGUMENT = '(params as { directory?: unknown } | null)?.directory'

// The text of the request handler from its first statement, the allow-list check, up to `at`. A
// forward in this stretch would reach the bridge before the check at `at` runs, so a test that the
// first forward after the check exists is not enough on its own: none may come before it either.
// The start is found by that statement and not by the registration, so the channel's name is not
// repeated here.
function beforeGate(index, at) {
  const opening = index.indexOf("if (typeof method !== 'string' || !ALLOWED.has(method))")
  assert.ok(opening >= 0 && opening < at, 'the gate is inside the request handler')
  return index.slice(opening, at)
}

test('the request handler refuses session.new, session.open, session.delete, session.purge and session.import before forwarding them', () => {
  const index = readFileSync('src/main/index.ts', 'utf8')
  const gate = /method === 'session\.new' \|\| method === 'session\.open' \|\| method === 'session\.delete' \|\| method === 'session\.purge' \|\| method === 'session\.import'\) \{\s*if \(!mayOpenSessionIn\(([^\n]*)\)\) \{\s*return \{ error/.exec(index)
  assert.ok(gate, 'an unoffered folder is answered with an error, unconditionally')
  assert.equal(gate[1], GATE_ARGUMENT, 'and what it checks is the directory the window named, not the whole of its params')
  assert.ok(index.indexOf('bridge.request(method', gate.index) > gate.index, 'and the check comes before the request is forwarded')
  assert.doesNotMatch(beforeGate(index, gate.index), /bridge\??\.request\(/, 'and nothing above the check forwards a request')
})

// Every method the window may send, placed by whether the bridge reads a directory from it. A method
// added to ALLOWED has to be put in one of these, so a new one that opens a session in a folder the
// window composed cannot go unnoticed because the three-method gate above never heard of it.
const GATED = ['session.new', 'session.open', 'session.delete', 'session.purge', 'session.import']
const NO_GATE = {
  'models.list': 'answered in the main process, which reads the configuration of the folder it is given and opens no session',
  'effort.get': 'answered with the folder of the session the window names, whose settings it reads, and the handle of that session, whose starting level it reads, and opens no session',
  'model.set': 'answered with the folder of the session the window names, whose settings rank the pick, and opens no session; the sanitiser drops a directory the window states',
  'session.list': 'the sanitiser drops a directory the window states, so the window cannot choose the store',
  'manifest.read': 'reads a store record and opens nothing',
  'connectors.preview': 'a stdio connector\'s own working folder, typed into the form',
  'connectors.connect': 'a stdio connector\'s own working folder, typed into the form',
  'plugins.add': 'a plugin source the person typed or picked, which the agent stages and lists before it installs anything, and opens no session',
  'session.folders.close': 'names a folder only to take it away from the session, which the agent refuses unless it is open there',
  'session.stats': 'reads records and opens no session; a directory it names is held to mayOpenSessionIn by a check of its own, since it may name none',
  'session.rename': 'a rename by handle names no directory; one by directory and id is held to mayOpenSessionIn by a check of its own',
}
const TAKES_NO_DIRECTORY = [
  'agent.info', 'session.fork', 'session.close', 'session.mode', 'session.sandbox', 'session.limit', 'session.variant', 'session.agent', 'session.rewind',
  'session.note', 'session.folders.list',
  'session.report.cost', 'session.report.context', 'session.report.request', 'session.report.status',
  'turn.send', 'turn.cancel', 'turn.interject', 'session.enhance', 'session.enhance.cancel', 'session.compact', 'session.compact.cancel', 'session.handoff', 'session.handoff.cancel', 'session.background', 'session.btw', 'session.recap', 'session.aside.cancel', 'session.goal', 'session.goal.continue', 'mentions.offer', 'mentions.take', 'mentions.named', 'confirm.reply', 'run.reply',
  'output.reply', 'vouch.reply', 'vet.reply', 'fetch.reply', 'server.reply', 'manifest.run',
  'manifest.reply', 'exposure.reply', 'mcp-server.reply', 'mcp-tools.reply', 'mcp-call.reply',
  'mcp-move.reply', 'host.reply', 'path.reply', 'plugin-hook.reply', 'ask.reply', 'trust.reply', 'rules.reply',
  // Opens the folder the bridge resolved from the checkout's settings and put in its question; the
  // window names only the question it answers.
  'folder.reply',
  // Reads or leaves the skills directory the bridge put in its question; the window names only
  // the question it answers.
  'shared-skills.reply',
  'permissions.list', 'permissions.check', 'permissions.revoke', 'memory.list',
  'doctor', 'changelog.read', 'window.title', 'schedule.command', 'schedule.list', 'schedule.pause', 'schedule.resume', 'schedule.clear', 'schedule.run', 'loop.command', 'watch.command', 'after.command', 'loops.list', 'hooks.inspect', 'language.get', 'language.set', 'usage_ping.get', 'usage_ping.set',
  'usage_ping.notice_due', 'usage_ping.mark_notice_shown', 'crash_reports.get', 'crash_reports.set',
  'crash_reports.notice_due', 'crash_reports.mark_notice_shown', 'tip_of_the_day.get', 'tip_of_the_day.set', 'connectors.list', 'connectors.disconnect',
  'connectors.remove',
  // Name an installed plugin, or the job and question an answer is for.
  'plugins.list', 'plugins.enable', 'plugins.disable', 'plugins.remove', 'plugins.update', 'plugins.reply', 'plugins.cancel',
  'settings.inspect', 'watches.list', 'watches.add', 'watches.stop', 'update.status',
  // Name the open session, and a checkout by the id the bridge listed it under.
  'checkouts.list', 'checkouts.diff', 'checkouts.apply',
  'accounts.list', 'accounts.signOut', 'effort.set',
  // Names the open session, whose project the bridge reads the settings of, and a model.
  'models.startOn',
  // Reads the roster of every project and opens nothing; the bridge takes no parameter for it.
  'background.list',
  // Takes a record's whole id and stops the process holding it; the session record is not touched.
  'session.background.stop',
]

test('every method the window may send is classified by whether it carries a directory', () => {
  const index = readFileSync('src/main/index.ts', 'utf8')
  const allowed = allowedMethods(index)
  assert.ok(allowed, 'the allow-list is a literal set the test can read')
  assert.ok(allowed.length > 40, 'the list was read whole')
  const placed = [...GATED, ...Object.keys(NO_GATE), ...TAKES_NO_DIRECTORY]
  assert.deepEqual(allowed.filter(name => !placed.includes(name)), [], 'a method added to ALLOWED is placed here, and gated if it opens or deletes a session by directory')
  assert.deepEqual(placed.filter(name => !allowed.includes(name)), [], 'and a name that left ALLOWED leaves this list')
  assert.equal(new Set(placed).size, placed.length, 'and no method is in two of the sets')
})
test('the request handler refuses a session.stats directory the app did not offer, and lets one with no directory through', () => {
  const index = readFileSync('src/main/index.ts', 'utf8')
  const gate = /if \(method === 'session\.stats'\) \{\s*const directory = ([^\n]*)\n\s*if \(directory !== undefined && directory !== null && !mayOpenSessionIn\(directory\)\) \{\s*return \{ error/.exec(index)
  assert.ok(gate, 'a named folder the app did not offer is answered with an error')
  assert.equal(gate[1], GATE_ARGUMENT, 'and what it checks is the directory the window named')
  assert.ok(index.indexOf('bridge.request(method', gate.index) > gate.index, 'and the check comes before the request is forwarded')
  assert.doesNotMatch(beforeGate(index, gate.index), /bridge\??\.request\(/, 'and nothing above the check forwards a request')
})
test('the request handler refuses a session.rename directory the app did not offer, and lets a rename by handle through', () => {
  const index = readFileSync('src/main/index.ts', 'utf8')
  const gate = /if \(method === 'session\.rename'\) \{\s*const directory = ([^\n]*)\n\s*if \(directory !== undefined && directory !== null && !mayOpenSessionIn\(directory\)\) \{\s*return \{ error/.exec(index)
  assert.ok(gate, 'a named folder the app did not offer is answered with an error')
  assert.equal(gate[1], GATE_ARGUMENT, 'and what it checks is the directory the window named')
  assert.ok(index.indexOf('bridge.request(method', gate.index) > gate.index, 'and the check comes before the request is forwarded')
  assert.doesNotMatch(beforeGate(index, gate.index), /bridge\??\.request\(/, 'and nothing above the check forwards a request')
})
test('the request handler forwards a session list through the sanitiser, which drops a directory', () => {
  const index = readFileSync('src/main/index.ts', 'utf8')
  assert.match(index, /bridge\.request\(method, sanitised\(method, params\)\)/, 'every method the window sends, session.list included, is forwarded sanitised')
})
