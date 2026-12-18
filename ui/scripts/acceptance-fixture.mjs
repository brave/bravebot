// The fixture the acceptance drivers share: an isolated profile holding one bot, and a bridge
// answered from the main process, so no agent and no model service is involved.
//
// `makeProfile` writes into fresh temporary directories, and the drivers launch with
// `--user-data-dir=<profile>` and `BRAVEBOT_HOME=<state>`, so neither the app's own state nor the
// bots file the agent keeps is the person's.
//
// The values at the bottom are test data the other mocked-bridge drivers (`drive-visual`,
// `drive-perf`, `drive-shown` and `drive-session-list`) repeat. A driver passes them to its own
// `app.evaluate` as an argument, because Playwright serialises that function and its body cannot
// refer to anything exported here.
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

export const idA = '11111111-1111-4111-8111-111111111111'
export const idB = '22222222-2222-4222-8222-222222222222'

/**
 * A temporary profile, state directory and project directory, with a Review Bot in the state
 * directory's `bots.json` and its memory file under the project. `copy` also creates the sibling
 * `<directory>-copy`.
 */
export function makeProfile({ conversations = [idA, idB], copy = false } = {}) {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-ux-profile-'))
  const directory = mkdtempSync(join(tmpdir(), 'bravebot-ux-project-'))
  if (copy) mkdirSync(`${directory}-copy`)
  const bot = {
    slug: 'review-bot',
    name: 'Review Bot',
    purpose: 'Review a disposable project and remember preferences.',
    avatar: 'review-bot',
    model: null,
    directory,
    session: idA,
    conversations,
    archived: 0,
    remembered: 0,
    quiet: 0,
    retired: 0,
    created: 1,
  }
  const state = join(profile, 'agent-state')
  mkdirSync(state)
  writeFileSync(join(state, 'bots.json'), JSON.stringify({ bots: [bot] }))
  writeFileSync(join(profile, 'bravebot-ui.json'), JSON.stringify({ recents: [directory] }))
  mkdirSync(join(directory, '.bravebot-ui/bots'), { recursive: true })
  writeFileSync(join(directory, '.bravebot-ui/bots/review-bot.md'), '# Preferences\n\n- Keep reviews concise.\n')
  return { profile, directory, state }
}

/**
 * Replace the bridge's handlers in the main process. Runs inside Electron, so it must close over
 * nothing in this module: `idA` and `idB` arrive in `options` and shadow the exports above.
 *
 * `settings` adds the `settings.inspect` answer. `nativePicker` answers the native folder picker
 * and installs no `bravebot:choose-directory` handler; without it that handler is replaced and the
 * picker is left alone. Both are never installed: the real handler records the chosen folder in the
 * main process, so replacing it as well as the dialog would change what the driver exercises.
 */
export function installAcceptanceBridge({ ipcMain, BrowserWindow, dialog }, { directory, idA, idB, settings, nativePicker, review }) {
  // The bridge sends a session's updated time in seconds and the renderer multiplies it by 1000.
  const updated = Math.floor(Date.now() / 1000)
  const rows = [
    { id: idA, title: 'Review the sample project' },
    { id: idB, title: 'Plan the next iteration' },
  ].map((r) => ({ ...r, directory, project: 'sample-project', branch: 'main', updated, bytes: 20 }))
  if (review) {
    rows[0].title = review.title
    for (const row of rows) row.project = review.project
  }
  const emit = (event, data, session = 's-' + idA) =>
    BrowserWindow.getAllWindows()[0].webContents.send('bravebot:event', { event, data, session })
  globalThis.ux = {
    emit,
    sent: [],
    // Every `*.reply` the window sent, in order, as `{ method, params }`.
    replies: [],
    // The folder of each session the app asked for, in order.
    created: [],
    configured: true,
    choose: directory,
    grants: {
      paths: [
        { path: '', shownPath: '""', integrity: 'trusted' },
        { path: 'private', shownPath: 'private', integrity: 'untrusted' },
      ],
      commands: [{ program: '/usr/bin/git', startedAs: '/usr/bin/git', args: ['status'], directory: '/work', shownDirectory: '.', display: 'git status' }],
    },
    // One sign-in of each standing, as `accounts.list` reports them. No row carries a key or a token.
    accounts: [
      { way: 'brave', id: null, name: 'Brave Premium', standing: 'signedIn', keyFrom: 'stored', detail: null, command: 'bravebot auth login brave', canSignOut: true, host: null },
      { way: 'gateway', id: 'openrouter', name: 'OpenRouter', standing: 'notSignedIn', keyFrom: null, detail: null, command: 'bravebot auth login gateway openrouter', canSignOut: false, host: 'openrouter.ai' },
      { way: 'gateway', id: 'broken', name: 'Broken gateway', standing: 'misconfigured', keyFrom: null, detail: 'The gateway block in settings.json names no address.', command: null, canSignOut: false, host: null },
      { way: 'chatgpt', id: null, name: 'ChatGPT', standing: 'notSignedIn', keyFrom: null, detail: null, command: 'bravebot auth login chatgpt', canSignOut: false, host: null },
      { way: 'xai', id: null, name: 'xAI', standing: 'unusable', keyFrom: null, detail: 'The stored xAI sign-in cannot be read. Sign in again.', command: 'bravebot auth login xai', canSignOut: true, host: null },
    ],
  }
  const replace = (name, fn) => {
    ipcMain.removeHandler(name)
    ipcMain.handle(name, fn)
  }
  if (nativePicker) {
    // The native picker is what grants a folder to a new bot, so it is the picker that is answered.
    dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [globalThis.ux.choose] })
  } else {
    replace('bravebot:choose-directory', () => globalThis.ux.choose)
  }
  replace('bravebot:request', async (_, method, p = {}) => {
    const ux = globalThis.ux
    if (review && method === 'board.get') {
      ux.boardReads = (ux.boardReads ?? 0) + 1
      if (ux.failReads > 0) {
        ux.failReads--
        return { error: { code: 'unavailable', message: 'Read failed' } }
      }
      return { ok: { board: ux.board ?? null } }
    }
    if (review && method === 'settings.inspect') return { ok: { swarm: { enabled: true, source: 'home', writable: true } } }
    if (review && method.startsWith('board.')) {
      ux.sent.push({ method, ...p })
      if (method === 'board.previewRetry') return { ok: { id: p.id, preview: 'one-use', status: 'failed',
        previous: ['stopped'], affected: ux.affected ?? review.affected } }
      if (method === 'board.setTarget') {
        if (ux.refuseTarget) return { error: { code: 'board_question_pending', message: 'Private details' } }
        if (ux.delayTarget) await new Promise(resolve => { ux.releaseTarget = resolve })
        ux.board = { ...ux.board, target: p.target, sequence: ux.board.sequence + 1 }
        if (ux.loseReply) return { error: { code: 'unavailable', message: 'Connection lost' } }
        return { ok: { board: ux.board, started: p.runReady, persisted: false } }
      }
      return { ok: {} }
    }
    if (method.endsWith('.reply')) {
      ux.replies.push({ method, params: p })
      return { ok: {} }
    }
    if (method === 'agent.info') return { ok: { configured: ux.configured, build: 'acceptance fixture', version: '1' } }
    // The composer's spend-limit and variant controls read these when a conversation opens.
    if (method === 'session.limit') return { ok: { limit: null, spent: 0 } }
    if (method === 'session.variant') return { ok: { model: p.model ?? null, offered: [], variant: null } }
    if (method === 'session.agent') return { ok: { definition: null, source: null, offered: [], fixed: false } }
    // The loop row beside the composer reads this, and an empty answer has no `loops` to count.
    if (method === 'loops.list') return { ok: { loops: [], soonest: null } }
    if (settings && method === 'settings.inspect') {
      return {
        ok: {
          build: 'acceptance fixture',
          configured: ux.configured,
          problem: ux.configured ? null : 'No model service configured.',
          model: null,
          brave: false,
          bedrock: false,
          providers: [],
          selected: null,
          layers: [],
          overrides: [],
          managed: { path: null, keys: [] },
          network: {
            roots: [],
            problem: null,
            trustsNothing: false,
            proxy: null,
            authenticated: false,
            unusableProxy: null,
            noProxy: null,
          },
        },
      }
    }
    if (method === 'doctor') {
      return { ok: { found: true, text: 'Backend not configured. Install a configured build or rebuild with the approved environment.' } }
    }
    if (method === 'window.title') return { ok: { title: p.name ? `Bravebot · ${p.name}` : 'Bravebot' } }
    if (method === 'changelog.read') return { ok: { version: '0.19.0', running: true, notes: ' - Added a thing. (#1)' } }
    if (method === 'session.note') return { ok: { noted: 'kept', notes: [{ turn: 1, text: String(p.text).trim() }] } }
    if (method === 'session.list') return { ok: { sessions: rows } }
    if (method === 'models.list') {
      return {
        ok: {
          defaultModel: 'sample/fast',
          warnings: [],
          models: [
            { id: 'sample/fast', name: 'Fast model', provider: 'Sample', premium: false, contextWindow: 200000, capabilities: ['text', 'tools', 'vision'] },
            { id: 'sample/deep', name: 'Deep model', provider: 'Sample', premium: false, contextWindow: 100000, capabilities: ['text', 'tools'] },
          ],
        },
      }
    }
    // A bot's home conversation and a new chat in the project can be open together, so a folder
    // other than the project's gets a handle of its own.
    if (method === 'session.new') {
      const where = p.directory ?? directory
      globalThis.ux.created.push(where)
      return { ok: { session: where === directory ? 's-new' : 's-home', directory: where, branch: 'main', model: 'sample/fast' } }
    }
    if (method === 'session.open') {
      return {
        ok: {
          session: 's-' + p.id,
          ...(review && { board: ux.board ?? null }),
          model: 'sample/fast',
          record: { ...rows.find((r) => r.id === p.id), started: 1, turns: 1, tokens: 100, build: 'fixture' },
          said:
            p.id === idA && review ? review.said : p.id === idA
              ? [
                  { kind: 'user', text: 'Review the project and show a code example.' },
                  {
                    kind: 'assistant',
                    text: 'The project is ready for review.\n\n```js\nconst message = "A long example line for testing wrapping and copying without losing content.";\nconsole.log(message);\n```\n\nSee [sample.txt](src/nested/sample.txt).',
                  },
                ]
              : [],
          todos: {},
          context: '',
          trust: { known: true, rules: [] },
          archived: 0,
          branchNote: null,
          buildNote: null,
          frontNote: null,
        },
      }
    }
    if (method === 'turn.send') {
      ux.sent.push(p)
      emit('turn.started', { turn: ux.sent.length }, p.session)
      return { ok: { turn: ux.sent.length } }
    }
    if (method === 'turn.cancel') {
      emit(
        'turn.error',
        {
          kind: 'cancelled',
          message: 'Cancelled by user',
          turn: 1,
          id: p.session === 's-new' ? '33333333-3333-4333-8333-333333333333' : p.session.slice(2),
        },
        p.session,
      )
      return { ok: {} }
    }
    if (method === 'permissions.list') return { ok: ux.grants }
    if (method === 'permissions.revoke') {
      if (p.kind === 'path') ux.grants.paths = ux.grants.paths.filter((g) => g.path !== p.path)
      else {
        // As the bridge does: only the entry held in the tree named, and nothing when none is.
        const named = p.command?.directory
        ux.grants.commands = ux.grants.commands.filter((c) => c.directory !== named)
      }
      return { ok: ux.grants }
    }
    if (method === 'accounts.list') return { ok: { accounts: ux.accounts } }
    if (method === 'accounts.signOut') {
      ux.accounts = ux.accounts.map((row) => row.way === p.way && row.id === (p.id ?? null) && row.canSignOut
        ? { ...row, standing: 'notSignedIn', keyFrom: null, detail: null, canSignOut: false }
        : row)
      return { ok: { accounts: ux.accounts } }
    }
    return { ok: {} }
  })
  replace('bravebot:bots:send', (_, p) => {
    globalThis.ux.sent.push(p)
    emit('turn.started', { turn: globalThis.ux.sent.length }, p.session)
    return { ok: { turn: globalThis.ux.sent.length } }
  })
  replace('bravebot:bots:summon', (_, p) => {
    globalThis.ux.sent.push({ ...p, summoned: true })
    emit('turn.started', { turn: globalThis.ux.sent.length }, p.session)
    return { ok: { turn: globalThis.ux.sent.length } }
  })
  replace('bravebot:files:list', () => ({ path: '', rows: [], truncated: false }))
  replace('bravebot:files:search', () => ({ paths: ['src/nested/sample.txt'], incomplete: false }))
  replace('bravebot:files:preview', (_, session, path) => ({ path, text: 'Alpha\nDelta\nGamma\n', truncated: false }))
  replace('bravebot:files:open', () => {
    globalThis.ux.opened = true
    return { status: 'opened' }
  })
  replace('bravebot:files:choose-attachments', () => [{ id: 'fixture-attachment', path: 'src/nested/sample.txt', bytes: 18 }])
}

/** Install the bridge in a launched app. The options are `installAcceptanceBridge`'s. */
export function installBridge(app, { directory, settings = false, nativePicker = false, review }) {
  return app.evaluate(installAcceptanceBridge, { directory, idA, idB, settings, nativePicker, ...(review && { review }) })
}

/** `emit` sends a bridge event to the window, and `done` finishes a turn. Both default to session A. */
export function eventsFor(app) {
  const emit = async (event, data, session = 's-' + idA) =>
    app.evaluate((_, v) => globalThis.ux.emit(v.event, v.data, v.session), { event, data, session })
  const done = async (session = 's-' + idA, reply = 'Review complete.') =>
    emit(
      'turn.done',
      {
        id: session.slice(2),
        turn: 1,
        reply,
        model: 'sample/fast',
        steps: 1,
        clean: true,
        tokens: 10,
        outputTokens: 10,
        notices: [],
        trust: { rules: [] },
        archived: 0,
      },
      session,
    )
  return { emit, done }
}

/** The `agent.info` answer of `drive-visual`, `drive-perf` and `drive-shown`. */
export const agentInfo = { configured: true, build: '0.9.0 (abc1234)', version: '1' }

/** The `models.list` answer of `drive-visual` and `drive-perf`: a premium model and a text-only one. */
export const threeModelList = {
  defaultModel: 'sample/fast',
  warnings: [],
  models: [
    { id: 'sample/fast', name: 'Fast model', provider: 'Sample', premium: false, contextWindow: 200000, capabilities: ['text', 'tools'] },
    { id: 'sample/deep', name: 'Deep model', provider: 'Sample', premium: true, contextWindow: 1000000, capabilities: ['text', 'tools'] },
    { id: 'other/small', name: 'Small model', provider: 'Other', premium: false, contextWindow: 32000, capabilities: ['text'] },
  ],
}

/** The `models.list` answer of `drive-shown` and `drive-session-list`. */
export const oneModelList = {
  defaultModel: 'sample/fast',
  warnings: [],
  models: [{ id: 'sample/fast', name: 'Fast model', provider: 'Sample', premium: false, contextWindow: 200000, capabilities: ['text', 'tools'] }],
}
