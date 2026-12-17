/**
 * The main process: one window, one agent, and a narrow channel between them.
 *
 * The security posture here is not boilerplate. This app drives a tool whose whole point
 * is that untrusted content cannot reach anything that decides, and a renderer with
 * filesystem access would undo that from the outside. So the renderer gets no Node, no
 * remote origins, and no navigation.
 */

import { saveHooks } from './agent-settings'
import { app, BrowserWindow, ipcMain, dialog, powerSaveBlocker } from 'electron'
import { openExternal, useOpenerJudge } from './external-open'
import { randomUUID } from 'node:crypto'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { Bridge, BridgeError } from './bridge'
import type { BridgeEvent, LogLevel } from '../shared/protocol'
import { parseLayout } from '../shared/layout'
import { parseView } from '../shared/view'
import { parseHidden } from '../shared/panels'
import { parseContextRef, parseWindowState } from '../shared/commands'
import { commandsReady, installMenu, popupContext, rebuildMenu, refreshMenu, useWindowOpener, windowClosed as menuWindowClosed } from './menu'
import { noteProject, recents } from './recents'
import { putHidden, putLayout, putTheme, putView, readState } from './state'
import { Caffeinate, trackTurns } from './caffeinate'
import { botsProblem, firstBotsRead, noteBotsFailure, useBotsBridge } from './bot-store'
import { eventQueue } from './event-queue'
import { isProjectPath } from '../shared/recents'
import { forgetFork, forks, noteFork } from './forks'
import {
  bot,
  bots,
  ensureHome,
  worksIn,
  ground,
  memory,
  noteBotArchived,
  noteBotMemory,
  noteBotNudged,
  noteBotSession,
  nudgeDue,
  releaseBotSession,
  retireBot,
  removeBot,
  forgetBotConversation,
  saveBotModel,
  readBotServers,
  saveBotServers,
  saveForm,
  migrateBot,
  owesCarryOver,
  carryOverPrompt,
  consolidationPrompt,
  AFTER_COMPACTION,
} from './bots'
import { botFolders, isBotModel, isServerSelection, type Bot } from '../shared/bots'
import { isSessionId, parseForkResult } from '../shared/forks'
import { conversationKey } from '../shared/experience'
import { rootForSession, forgetRoot, list, noteRoot, noteAnsweredFolders, open as openInApp, preview, search, chooseAttachments, chooseFolder, attachmentPaths } from './files'
import { heldSessions, modelSetParams, sanitised } from './sanitise'
import { SIGN_IN_ORIGINS, SignIn, opensExternally } from './sign-in'
import {
  closeSignInWindow, handleSignInWindow, showSignInWindow, updateSignInWindow,
} from './sign-in-window'
import { KeyEntry } from './key-entry'
import { closeKeyWindow, handleKeyWindow, showKeyWindow } from './key-window'
import { SendRefused, forgetDrops, stageDrops, withDrops } from './drops'
import { cleanPaste, clipboardPng, forgetPastes, stagePaste, withPastes } from './pastes'
import { isSubpath } from '../shared/files'
import { chooseDirectory, mayOpenSessionIn, offerDirectories } from './opened'
import { deletedConversations } from './deleted'
import {
  parseExportRequest,
  suggestedFilename,
  toMarkdown,
  toPlainText,
  withExtension,
  type ExportFormat,
  type ExportOutcome,
} from '../shared/export'
import { printToPdf } from './export'
import { applyNativeAppearance } from './theme'
import { relaunchUnlessRunning } from './relaunch'
import { rendererUrl } from './renderer-url'
import { parseAppearance } from '../shared/theme'
import { readExperience, removeConversation, writeExperience } from './experience'
import { compose as composeReport, openPage, save as saveReport, showLog, type Ask } from './bug-report'
import { faultReporter } from './window-fault'
import { editMemory, memoryHistory, snapshotMemory, removeMemoryHistory, tidyMemory } from './memory'
import { forgetSummons, noteTurnEnded, summons } from './summons'
import { Summoning, sendSummonedTurn, type Answer, type Services } from './summon-turn'
import { refusedAgentPick, sendAddressedTurn } from './addressing'
import { raiseMainWindow, takeSingleInstance } from './single-instance'
import { REQUEST_CHANNEL } from '../shared/channels'

/**
 * The app takes the identity that the Windows installer's Start menu entry carries. Windows groups
 * the app's windows and a taskbar pin under it, rather than under the executable, which is a
 * different one in each installed version.
 */
if (process.platform === 'win32') app.setAppUserModelId('com.brave.bravebot')

/**
 * One instance per user-data profile, taken before anything makes a window, reads state or starts
 * the agent. A launch that does not get the lock quits and the code below starts nothing for it:
 * `whenReady` is only waited on when `primary` is true. A later launch raises the main window and
 * nothing it passed is read.
 */
const primary = takeSingleInstance(app, () => raiseMainWindow(app, window, createWindow))

/**
 * Which live session belongs to which bot, for the length of this run.
 *
 * A handle is per-process and means nothing on disk, so this is not written down. It exists to
 * answer one question at the moment the agent answers it: a `turn.done` names a handle and carries
 * the session's durable id and its compaction count, and this is what turns that into a bot.
 *
 * Keyed by handle rather than by bot, because the events arrive keyed that way and because a bot
 * whose session was closed and reopened is a new handle for the same bot.
 */
const botHandles = new Map<string, string>()
const runningHandles = new Set<string>()
/** Keeps the computer awake while a turn runs, when the window's setting says so (CMD-12). */
let caffeinate: Caffeinate | null = null

/**
 * The handles currently running a turn this app sent rather than a person.
 *
 * One job: a consolidation ends in a `turn.done` like any other, and the hook that decides to send
 * one is reading `turn.done`. Without this a compaction would be answered by a turn, whose own
 * completion would be answered by another, forever — and each would be grounded, so the loop would
 * also be the most expensive one available.
 *
 * Not written down, for the same reason `botHandles` is not: a handle means nothing across runs,
 * and a consolidation left running when the process died is not one this process can finish.
 */
const consolidating = new Set<string>()

/**
 * The handles whose bot was given a definition by the turn in flight, and so is owed a turn asking
 * it to carry its old notes over once that turn ends (MEMORY-11).
 *
 * Not written down, for the reason `consolidating` is not. A handle lost with the process leaves
 * the old notes where they were, still recorded as untrusted, and the person can ask for them.
 */
const owedCarryOver = new Set<string>()

/** The handles running a turn a person summoned a bot for (MEMORY-14). See `Summoning`. */
const summoning = new Summoning()

let window: BrowserWindow | null = null

/**
 * Send to the window's page, or nothing where it has gone. Focus and blur events, bridge messages
 * and a consolidation ending can all arrive while the page is closing, reloading or has crashed,
 * and Electron logs "Render frame was disposed" for a message sent to a frame that is gone. There
 * is nobody left to receive it. The frame is checked rather than the send wrapped, because
 * Electron catches that failure itself and logs it before returning.
 */
function tell(channel: string, ...args: unknown[]): void {
  const contents = window?.webContents
  if (!contents || contents.isDestroyed()) return
  let frame
  try {
    frame = contents.mainFrame
  } catch {
    return
  }
  if (frame.isDestroyed() || frame.detached) return
  frame.send(channel, ...args)
}

let bridge: Bridge | null = null
// Model discovery uses its own process so a slow listing never blocks live turn replies.
let selectedSettings: string | null = null
// The diagnostic log level chosen in this app run (DIAG-11), for the bridge of each window made.
let diagnosticLogLevel: LogLevel = 'error'
let watchClock: ReturnType<typeof setInterval> | null = null
let pollingWatches = false
// The sessions whose window has lines waiting in its queue. The bridge cannot see that queue, so a
// loop's tick in one of them is held here until the window says the queue is empty (LOOP-6).
let queuedSessions: string[] = []
let modelListingGeneration = 0
let modelListingDirectory: string | undefined
let modelListing: Promise<unknown> | null = null
function listModels(directory?: string): Promise<unknown> {
  if (modelListing && modelListingDirectory === directory) return modelListing
  modelListingDirectory = directory
  const generation = ++modelListingGeneration
  const discovery = new Bridge(() => {}, selectedSettings)
  let timer: ReturnType<typeof setTimeout>
  modelListing = Promise.race([
    discovery.request('models.list', { directory }),
    new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error('Model discovery timed out. Try again.')), 60000)
    }),
  ]).finally(() => {
    clearTimeout(timer)
    discovery.dispose()
    if (generation === modelListingGeneration) modelListing = null
  })
  return modelListing
}

const askAgent = (method: string, params: Record<string, unknown>): Promise<unknown> =>
  bridge ? bridge.request(method, params) : Promise.reject(new Error('The agent is not running.'))

/**
 * The window's sign-in to the ChatGPT and xAI accounts and an AWS account. Asked through
 * `bravebot:signIn` and never through `bravebot:request`: `accounts.signIn` and
 * `accounts.cancelSignIn` are not in `ALLOWED`.
 */
const signIn = new SignIn<BrowserWindow>({
  ask: askAgent,
  window: () => window,
  showMessageBox: (parent, options) => dialog.showMessageBox(parent, options),
  openExternal: (url) => openExternal(url),
  tell: (notice) => tell('bravebot:signIn:event', notice),
  showWindow: (state) => showSignInWindow(state, window, () => void signIn.cancelShown()),
  updateWindow: updateSignInWindow,
  closeWindow: closeSignInWindow,
  // What the pickers were listed is from before the sign-in.
  changed: () => { modelListing = null },
  origins: () => SIGN_IN_ORIGINS,
  otherBusy: (): boolean => keyEntry.busy(),
  now: () => Date.now(),
})

/**
 * The window's entry of a Brave Premium or gateway key. Asked through `bravebot:enterKey` and never
 * through `bravebot:request`: `accounts.keyBefore` and `accounts.storeKey` are not in `ALLOWED`.
 */
const keyEntry = new KeyEntry<BrowserWindow>({
  ask: askAgent,
  window: () => window,
  tell: (notice) => tell('bravebot:enterKey:event', notice),
  showWindow: (state) => showKeyWindow(state, window, () => keyEntry.cancel()),
  closeWindow: closeKeyWindow,
  changed: () => { modelListing = null },
  otherBusy: (): boolean => signIn.busy(),
  now: () => Date.now(),
})


/**
 * Send a turn as a bot, which is the only path that may name a file.
 *
 * Two callers and one composition on purpose. `turn.send` takes two lists of paths and admits both
 * to the planner as trusted context, so *where* those paths come from is the whole security story
 * of this feature — a window that could name one would be a window that could have the planner read
 * anything on the machine. Both callers hand over a bot; neither hands over a path.
 *
 * Which paths a bot may contribute is `ground`'s question, and its answer is one: the briefing this
 * process composed. The bot's memory is not among them, because its words are the model's own.
 *
 * `grounded` decides how much is attached. `nudge` decides only what the briefing says once it has
 * been decided to attach it, and is meaningless without it.
 *
 * `composed` says this process wrote the prompt rather than a person typing it, and is the whole
 * of what makes a reopened transcript draw it as house-keeping. It is a tag on the record and not
 * a word in the prompt, so nothing a person can type into the composer can earn that row.
 */
async function sendBotTurn(
  session: string,
  held: Bot,
  prompt: string,
  options: {
    grounded: boolean
    nudge?: boolean
    recall?: boolean
    model?: string | null
    attachments?: unknown
    composed?: 'consolidation'
    staged?: { drops?: unknown; pastes?: unknown }
    shown?: unknown
  },
): Promise<Answer> {
  const { grounded, nudge = false, recall = true, model, attachments, composed, staged, shown } = options
  if (!bridge) return { error: { code: 'no_bridge', message: 'the agent is not running' } }

  // The folder the agent confirmed this session runs in, never one the window named. A bot only
  // works where `worksIn` allows, because grounding seeds a file there.
  const folder = rootForSession(session)
  if (!worksIn(held, folder)) {
    return { error: { code: 'not_this_bots_folder', message: `${held.name} has not been given this folder` } }
  }

  // A bot made before definitions is given one first, and its old memory is recorded as untrusted
  // (MEMORY-11). Nothing is sent until that has happened, so a briefing never names the old path
  // of a bot whose notes are not yet recorded.
  const owes = owesCarryOver(held, folder)
  try {
    held = await migrateBot(held, (method, params) => bridge!.request(method, params))
  } catch (error) {
    return { error: { code: 'no_definition', message: `${held.name} could not be given a definition: ${String(error)}` } }
  }
  botHandles.set(session, held.slug)
  if (owes) owedCarryOver.add(session)

  // Each call is one send, and the agent requires a new id for each (RPCVIEW-10).
  const params: Record<string, unknown> = { session, prompt, messageId: randomUUID() }
  // `recall` is left off entirely in the ordinary case rather than sent as `true`. The agent
  // defaults it that way, and a parameter that only ever appears when it is doing something is a
  // parameter somebody reading the wire can see the point of.
  if (!recall) params.recall = recall
  // Left off entirely for the ordinary case, for the same reason `recall` is: a person typed it,
  // and the agent's default for an absent tag says exactly that.
  if (composed) params.composed = composed
  // The line as the window's box showed it, where the bridge reads the `@` names (NAME-12). It can
  // only narrow them: the bridge keeps no name the prompt does not also give.
  if (typeof shown === 'string') params.shown = shown
  const selectedModel = held.model ?? model
  if (selectedModel !== undefined) params.model = selectedModel
  if (held.definition !== null) {
    // Every turn in this bot's conversation is addressed to its definition (MEMORY-10), the ones
    // this process composes included. The name is the row's, judged a slug when it was stored, and
    // never anything a window or a reply said. The purpose reaches the run as the definition's body
    // and the memory's path as the agent puts it, so there is no briefing to attach and nothing
    // for `grounded` to decide.
    params.definition = held.definition
  } else if (grounded) {
    // Made afresh on the way into every send rather than once when the bot was created. A file a
    // turn names and cannot read is not a smaller turn, it is a failed one — so a memory deleted
    // by a `git clean`, or a branch switched to one that never had it, is repaired here instead of
    // ending the turn inside the agent with a message about a path.
    const paths = ground(held, folder, nudge)
    if (!paths) {
      return {
        error: {
          code: 'no_checkout',
          message: `${held.name} works in ${folder}, which cannot be written to`,
        },
      }
    }
    // The briefing alone. `dropped` and `files` are both admitted as trusted context, so the only
    // path that may go in either is one whose every byte this process wrote: see `ground`.
    params.dropped = [paths.ground]
  }

  try {
    // The bridge adds the files the prompt names with `@`, and none for a prompt `composed` says
    // this process wrote.
    params.files = [...((params.files as string[] | undefined) ?? []), ...attachmentPaths(session, attachments)]
    // What the person dropped goes after the briefing, which stays first in `dropped`.
    const carried = withPastes(session, staged?.pastes, withDrops(session, staged?.drops, params))
    return { ok: await bridge.request('turn.send', carried) }
  } catch (error) {
    if (error instanceof SendRefused) {
      return { error: { code: 'bad_request', message: error.message } }
    }
    if (error instanceof BridgeError) {
      return { error: { code: error.code, message: error.message } }
    }
    return { error: { code: 'internal', message: String(error) } }
  }
}

/**
 * Send one turn addressed to a bot a person picked in the composer (MEMORY-14), with this
 * process's own services. The send is `sendSummonedTurn`.
 */
function summonedTurn(
  session: string,
  summoned: Bot,
  prompt: string,
  options: { model?: string | null; attachments?: unknown; staged?: { drops?: unknown; pastes?: unknown }; shown?: unknown },
): Promise<Answer> {
  return sendSummonedTurn(
    summonServices(),
    session,
    summoned,
    prompt,
    { model: options.model, attachments: options.attachments, drops: options.staged?.drops, pastes: options.staged?.pastes, shown: options.shown },
  )
}

/**
 * Send one turn addressed to a definition a person picked in the composer (ADDRESS-3), with the
 * services a summon uses. The send is `sendAddressedTurn`.
 */
function addressedTurn(
  session: string,
  name: unknown,
  prompt: string,
  options: { model?: string | null; attachments?: unknown; staged?: { drops?: unknown; pastes?: unknown }; shown?: unknown },
): Promise<Answer> {
  return sendAddressedTurn(
    summonServices(),
    session,
    name,
    prompt,
    { model: options.model, attachments: options.attachments, drops: options.staged?.drops, pastes: options.staged?.pastes, shown: options.shown },
  )
}

/** This process's services for a turn sent from a composer pick. See `Services`. */
function summonServices(): Services {
  return {
    request: bridge ? (method, params) => bridge!.request(method, params) : null,
    summoning,
    folderOf: rootForSession,
    ownerOf: async (handle, folder) => botHandles.get(handle) ?? (await bots()).find((each) => each.home === folder)?.slug,
    adopt: (handle, slug) => { botHandles.set(handle, slug) },
    migrate: migrateBot,
    host: async (handle, slug, folder, request) => {
      const held = await bot(slug)
      if (!held) return null
      // As `sendBotTurn` does: the old notes are recorded before a definition replaces them, and
      // are asked about once the turn that gave the bot one has ended.
      const owes = owesCarryOver(held, folder)
      const migrated = await migrateBot(held, request)
      if (owes) owedCarryOver.add(handle)
      return migrated
    },
    carry: (handle, params, carried) => {
      params.files = attachmentPaths(handle, carried.attachments)
      return withPastes(handle, carried.pastes, withDrops(handle, carried.drops, params))
    },
    failure: (error) => {
      if (error instanceof SendRefused) return { code: 'bad_request', message: error.message }
      if (error instanceof BridgeError) return { code: error.code, message: error.message }
      return { code: 'internal', message: String(error) }
    },
  }
}

/**
 * Answer a compaction with a turn asking the bot to bring its memory up to date.
 *
 * Sent grounded, which is not an extra cost: the compaction has just made the briefing due, so the
 * user's next prompt would have carried it anyway. This spends the round trip and the attachment
 * together, and the window is told so it can stop expecting to send one.
 *
 * Everything about this is best-effort. A failure to consolidate is a memory that stays as it was,
 * which is exactly where it would have stayed had none of this existed — so nothing here surfaces
 * an error of its own, and the `turn.error` the window is about to receive is the whole report.
 */
/**
 * Tell the window a consolidation is over, and whether the briefing went with it.
 *
 * `delivered` is the whole of what the window does with this. A consolidation that ran carried the
 * briefing, so the session is grounded again and the next thing somebody types must not carry it a
 * second time — but one that never left, because the checkout is gone or a turn was already in
 * flight, delivered nothing, and saying otherwise would cost the bot its briefing over a turn that
 * did not happen.
 */
function ended(session: string, slug: string | null, delivered: boolean): void {
  tell('bravebot:bots:consolidated', { session, slug, delivered })
}

async function consolidate(
  session: string,
  slug: string,
  compose: (held: Bot) => string = (held) => consolidationPrompt(held, AFTER_COMPACTION),
): Promise<void> {
  const held = await bot(slug)
  if (!held) return
  // Set before the send rather than after it, because the answer can arrive before an `await`
  // resumes and a flag set late is a flag that was never set.
  consolidating.add(session)
  tell('bravebot:bots:consolidating', { session, slug })
  const answer = await sendBotTurn(session, held, compose(held), {
    grounded: true,
    // Nobody typed this, so it is not something anybody should find by pressing up — in this
    // window or in the terminal front-end, which shares the same history file. It does not name
    // the session either. See `recall` in `bridge.rs`.
    recall: false,
    // And the record says so, which is what a transcript reopened later reads. The two are
    // separate answers: `recall` is about the history file, this is about what the message is.
    composed: 'consolidation',
  }).catch(() => ({ error: { code: 'internal', message: 'consolidation failed' } }))
  if (answer.error) {
    consolidating.delete(session)
    ended(session, slug, false)
  }
}

// An unpackaged run is Electron's own bundle, which carries Electron's icon. A packaged app has
// its own, written by the packager, and `build/` is not shipped, so this is only for `pnpm run dev`
// and `pnpm start`. macOS takes `icon.png`, the same rendering `icon.icns` holds at 1024, because
// the dock cannot load an `.icns` from a path; Windows and Linux take a bitmap for the window.
const DEV_ICON_DIR = join(__dirname, '../../build')
const devIcon = app.isPackaged ? undefined : join(DEV_ICON_DIR, process.platform === 'win32' ? 'icon.ico' : 'icons/256x256.png')

const recorded = (work: Promise<unknown>): Promise<unknown> => work.catch(noteBotsFailure)

async function record(message: BridgeEvent): Promise<(() => void) | void> {
  // What this app has to say about the event, held until the event itself has been sent.
  let after: (() => void) | null = null
  // Two things a bot needs to remember are only ever said here, and only by the agent: the
  // durable id of the session behind it — which becomes real on the turn that first writes a
  // record, not before — and how much compaction has taken out of that session, which is what
  // decides when its briefing has to be given again.
  //
  // Read off the event and never off anything a window asked for, the same promise the recents
  // list and the fork lineage each make one screen up. The window can ask a bot to speak; it
  // cannot tell this process what the answer was.
  if (message.event === 'turn.done' && typeof message.session === 'string') {
    const handle = message.session
    const slug = botHandles.get(handle)
    const folder = rootForSession(handle)
    const pending = summoning.finish(handle)
    // Which bot answered is the pick's, and where is the agent's answer (MEMORY-14). The reply is
    // carried for the card and nothing here reads it.
    const { id, prompt } = message.data
    if (folder && id && typeof prompt === 'number') noteTurnEnded({ directory: folder, id }, prompt, pending, message.data.reply)
    if (slug && folder) {
      if (message.data.id) await recorded(noteBotSession(slug, message.data.id, folder, prompt ?? undefined))
      // Read before `noteBotArchived` moves it, because the comparison *is* the signal: the
      // archive rises exactly once per compaction that actually happened, which is the only
      // reliable way to learn that one did. See the note on `Bot.archived`.
      const known = await bot(slug)
      const before = known?.archived ?? 0
      await recorded(noteBotArchived(slug, message.data.archived))
      // Whether the bot wrote anything down during the turn that has just ended. Asked of every
      // turn including a consolidation's own, so a consolidation that worked is what resets the
      // count that would otherwise have nudged.
      await recorded(noteBotMemory(slug, folder))
      try { await snapshotMemory(slug, folder) } catch { /* Memory itself remains available if history storage fails. */ }

      // A consolidation ending is the end of it. Answering it with another would be a loop.
      if (consolidating.delete(handle)) {
        // Keep the queue held until the ordered completion announcement releases it.
        message.data.consolidating = true
        after = () => ended(handle, slug, true)
      }
      else if (message.data.archived > before) {
        message.data.consolidating = true
        after = () => void consolidate(handle, slug)
      }
      // The turn that gave the bot its definition has ended, so the old notes can be asked about
      // without a person's own line being in flight. Behind a compaction's consolidation, which
      // is owed first, and so sent after whichever turn next ends without one.
      else if (owedCarryOver.delete(handle)) {
        message.data.consolidating = true
        after = () => void consolidate(handle, slug, carryOverPrompt)
      }
    }
  }
  // A turn this app sent can fail like any other, and a flag left set would mean the next
  // compaction went unanswered in silence. Cleared without a word to the window beyond the
  // ordinary `turn.error` it is about to receive.
  if (message.event === 'turn.error' && typeof message.session === 'string') {
    const handle = message.session
    summoning.abandon(handle)
    const slug = botHandles.get(handle)
    const folder = rootForSession(handle)
    if (slug && folder && message.data.id) await recorded(noteBotSession(slug, message.data.id, folder))
    if (consolidating.delete(handle)) {
      after = () => ended(handle, botHandles.get(handle) ?? null, true)
    }
  }

  return after ?? undefined
}

const deliver = eventQueue({
  prepare: record,
  tell: (message) => tell('bravebot:event', message),
  report: (error) => reportFault({
    kind: 'bots',
    reason: error instanceof Error ? error.message : String(error),
  }),
})

function createWindow(): void {
  // The main window's title follows the page title, which the renderer sets from the session on
  // screen (`useWindowTitle`). Do not prevent `page-title-updated` here as small-window.ts does,
  // or the title stops changing.
  window = new BrowserWindow({
    ...(devIcon && process.platform !== 'darwin' ? { icon: devIcon } : {}),
    width: 1280,
    height: 820,
    minWidth: 900,
    minHeight: 560,
    show: false,
    // Keep native window controls on Linux; inset traffic lights and vibrancy are macOS-only.
    ...(process.platform === 'darwin'
      ? {
          titleBarStyle: 'hiddenInset' as const,
          trafficLightPosition: { x: 16, y: 24 },
          vibrancy: 'sidebar' as const,
          backgroundColor: '#00000000',
        }
      : { backgroundColor: '#141415' }),
    webPreferences: {
      preload: join(__dirname, '../preload/index.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      webviewTag: false,
    },
  })
  const created = window

  window.once('ready-to-show', () => window?.show())
  // The renderer quiets its accents while the window is in the background, as native windows do.
  window.on('focus', () => tell('bravebot:window:active', true))
  window.on('blur', () => tell('bravebot:window:active', false))

  // Nothing in this app navigates anywhere. A link opens in the user's browser, and an
  // in-window navigation is refused outright rather than sandboxed.
  window.webContents.setWindowOpenHandler(({ url }) => {
    if (opensExternally(url)) void openExternal(url)
    return { action: 'deny' }
  })
  window.webContents.on('will-navigate', (event) => event.preventDefault())
  // The page's process ending is the one failure the page cannot report itself (DIAG-10).
  window.webContents.on('render-process-gone', (_event, details) =>
    reportFault({ kind: 'renderer_gone', reason: details.reason, exit: details.exitCode }))

  bridge = new Bridge((message) => {
    trackTurns(runningHandles, message)
    caffeinate?.setBusy(runningHandles.size > 0)
    // A sign-in's URL, address and code stay in this process; the page is told a reduced notice.
    if (signIn.handle(message)) return
    // One at a time per session: a turn's end waits for its row to be written, and an event of
    // another session is not held behind it.
    deliver(message)
  }, selectedSettings, diagnosticLogLevel)
  useBotsBridge((method, params) => (bridge ? bridge.request(method, params) : Promise.reject(new Error('The agent is not running, so the bots cannot be reached.'))))
  useOpenerJudge((method, params) => (bridge ? bridge.request(method, params) : Promise.reject(new Error('The agent is not running, so the opener cannot be judged.'))))

  if (watchClock) clearInterval(watchClock)
  // One clock for the watches and the loops. A loop's tick is sent from here and never by the
  // window, so a loop ticks whether or not the window does anything, and the window cannot send
  // one early: `loops.poll` is not in [`ALLOWED`].
  watchClock = setInterval(() => {
    if (!bridge || !window || pollingWatches) return
    pollingWatches = true
    const asking = bridge
    void asking.request('watches.poll').catch(() => {})
      .then(() => asking.request('loops.poll', { held: queuedSessions })).catch(() => {})
      .finally(() => { pollingWatches = false })
  }, 1000)
  window.on('closed', () => {
    if (window !== created) return
    if (watchClock) clearInterval(watchClock)
    watchClock = null
  })

  // The first read of the bots moves any held in `bravebot-ui.json` to the bots file, and this
  // app's next write of that file drops them from it. The page is loaded after that read, or after
  // `FIRST_READ_WAIT_MS` when the agent does not answer, and `state.ts` holds its writes until a
  // read has answered.
  void firstBotsRead().then(() => {
    const devServer = rendererUrl(app)
    if (devServer) void window?.loadURL(devServer)
    else void window?.loadFile(join(__dirname, '../renderer/index.html'))
  })

  // A window built after this one owns the state below, so a late close of this one leaves it.
  window.on('closed', () => {
    menuWindowClosed(created)
    if (window !== created) return
    signIn.abandon()
    keyEntry.abandon()
    bridge?.dispose()
    bridge = null
    runningHandles.clear()
    queuedSessions = []
    caffeinate?.windowClosed()
    botHandles.clear()
    owedCarryOver.clear()
    window = null
  })

  // Built here rather than once at startup, because the menu holds the window it delivers a
  // chosen item to. On macOS closing the last window does not quit the app, and clicking the
  // dock icon or choosing File > New Chat builds a new one. The menu is told when a window
  // closes, so no item points at a window that is gone.
  applyNativeAppearance(parseAppearance(readState().theme))
  installMenu(window)
}

/**
 * The methods the renderer may call.
 *
 * An allow-list rather than a pass-through: the renderer names a method and the main
 * process decides whether that is a method at all. A generic "send anything to the
 * agent" channel would make the preload's narrowness decorative.
 */
const ALLOWED = new Set([
  'agent.info',
  'models.list',
  // Asked of the session's bridge, which knows the session's recorded model and project.
  'models.startOn',
  'session.list',
  'background.list',
  'session.open',
  'session.new',
  'session.fork',
  'session.delete',
  'session.purge',
  'session.import',
  'session.close',
  'session.mode',
  'session.sandbox',
  'session.limit',
  'session.variant',
  // Reading or picking the agent every turn of a chat is addressed to (ADDRESS-3). The handler
  // below refuses a pick in a bot's chat.
  'session.agent',
  'session.rewind',
  'session.note',
  'session.rename',
  // The folders a chat has open beside its project, and closing one (TRUST-9). Opening one is not
  // here: `session.folders.add` is called only by `bravebot:folders:add` below, with the folder the
  // native picker returned, so the window cannot name a folder for the agent to open and trust.
  'session.folders.list',
  'session.folders.close',
  // What a chat has spent, what its last request was made of, and the request itself (CMD-15,
  // CMD-19, TRACE-9), and the status of the chat (CMD-8). Read-only, and answered while a turn
  // runs.
  'session.report.cost',
  'session.report.context',
  'session.report.request',
  'session.report.status',
  // What recorded sessions spent, overall or for one project (CLI-37). Read-only. A directory it
  // names is held to the folders this app offered, in the handler below.
  'session.stats',
  'turn.send',
  'turn.cancel',
  'turn.interject',
  'session.enhance',
  'session.enhance.cancel',
  // Shortening the conversation from the Chat menu, and stopping that (CMD-34).
  'session.compact',
  'session.compact.cancel',
  // Asking for a brief to start a new chat from, and stopping that (SESSION-34, CMD-34).
  'session.handoff',
  'session.handoff.cancel',
  // Handing an open chat to a background session, which closes it here (BG-2, CMD-34).
  'session.background',
  // Stopping a background session from a chat row's right-click menu, which keeps its record (BG-11).
  'session.background.stop',
  // A typed `/btw` or `/recap` (CMD-8, CMD-16): a question over the exchange, never a turn.
  'session.btw',
  'session.recap',
  'session.aside.cancel',
  // A typed `/goal` (CMD-1, GOAL-1), and the goal's next step once the queued prompts have gone.
  'session.goal',
  'session.goal.continue',
  'mentions.offer',
  'mentions.take',
  'mentions.named',
  'confirm.reply',
  'run.reply',
  'output.reply',
  'vouch.reply',
  'vet.reply',
  'fetch.reply',
  'server.reply',
  'manifest.run',
  'manifest.read',
  'manifest.reply',
  'exposure.reply',
  'mcp-server.reply',
  'mcp-tools.reply',
  'mcp-call.reply',
  'mcp-move.reply',
  'host.reply',
  'path.reply',
  'plugin-hook.reply',
  'ask.reply',
  'trust.reply',
  'rules.reply',
  'folder.reply',
  'permissions.list',
  'permissions.check',
  'permissions.revoke',
  // Each definition's memory path and standing (MEMORY-12). No memory file is read.
  'memory.list',
  'doctor',
  'changelog.read',
  'schedule.command',
  'schedule.list',
  'schedule.pause',
  'schedule.resume',
  'schedule.clear',
  'schedule.run',
  // A typed `/loop` line (LOOP-3), and the loops a session holds, for the row under the composer
  // (LOOP-13). Sending a due tick is `loops.poll`, which only the clock in this process calls.
  'loop.command',
  // A typed `/after` line, which takes a place among the same loops (LOOP-18).
  'after.command',
  'loops.list',
  // A typed `/watch` line, which lists, stops or adds a watch (FSWATCH-13).
  'watch.command',
  // The text of the window's own title, for the name and state the window gives (PANEL-19).
  'window.title',
  'hooks.inspect',
  'effort.get',
  'effort.set',
  // Records a model pick where `/model` records it, for every later session (BACKEND-11).
  'model.set',
  'language.get',
  'language.set',
  // The usage ping switch, kept in the file `/config` keeps.
  'usage_ping.get',
  'usage_ping.set',
  // Whether the one-time notice about it is due, and recording that it was shown.
  'usage_ping.notice_due',
  'usage_ping.mark_notice_shown',
  // The crash reports switch, kept in the settings file of the person who runs this, and the
  // one-time notice about them with the record that it was shown.
  'crash_reports.get',
  'crash_reports.set',
  'crash_reports.notice_due',
  'crash_reports.mark_notice_shown',
  // Tip of the Day preference and catalog, shared with the terminal.
  'tip_of_the_day.get',
  'tip_of_the_day.set',
  'connectors.list',
  'connectors.preview',
  'connectors.connect',
  'connectors.disconnect',
  'connectors.remove',
  // Plugins, from the settings page a person works (PLUGIN-1, PLUGIN-11). `plugins.add` takes the
  // source the person typed; a folder is picked through `bravebot:plugins:choose-folder` below.
  // Each question an add or an update puts arrives as the `plugins.question` event and is answered
  // with `plugins.reply`, and the end of the job arrives as `plugins.ended`. The bridge refuses all
  // of them to a host client.
  'plugins.list',
  'plugins.enable',
  'plugins.disable',
  'plugins.remove',
  'plugins.add',
  'plugins.update',
  'plugins.reply',
  'plugins.cancel',
  'settings.inspect',
  'watches.list',
  'watches.add',
  'watches.stop',
  // Whether a newer release is recorded and never which one (UPDATE-12).
  'update.status',
  // The sign-ins and their standing, and forgetting one. Starting a sign-in is `bravebot:signIn`.
  'accounts.list',
  'accounts.signOut',
])

/**
 * The bridge, for the bug report's four channels, which ask it on the window's behalf.
 *
 * `bug-report.compose` is not in [`ALLOWED`]: the window is handed the report through its own
 * channel, with this app's version stated here rather than by the window.
 */
const askBridge: Ask = (method, params) =>
  bridge ? bridge.request(method, params) : Promise.reject(new Error('the agent is not running'))

/** What the page and Electron say about a failure, forwarded for the agent to log (DIAG-10). */
const reportFault = faultReporter(askBridge)

/** What the save sheet offers per format. */
const FILTERS: Record<ExportFormat, Electron.FileFilter> = {
  txt: { name: 'Plain Text', extensions: ['txt'] },
  md: { name: 'Markdown', extensions: ['md', 'markdown'] },
  pdf: { name: 'PDF', extensions: ['pdf'] },
}

/**
 * Remember where a session that has just started is working, for the file tree.
 *
 * The handle comes off the answer in every case. The directory comes off the answer too where
 * there is one — an opened session carries its record, a forked one its own directory — and off
 * the request for `session.new`, which answers with a handle and a branch and nothing else. That
 * one path has already passed `mayOpenSessionIn` in the handler, so it is a folder the picker or a
 * list this process keeps handed over, and is checked as a project path before it becomes a root.
 */
function noteOpenedRoot(method: string, params: unknown, ok: unknown): void {
  if (method !== 'session.open' && method !== 'session.new' && method !== 'session.fork') return
  if (typeof ok !== 'object' || ok === null) return
  const answer = ok as Record<string, unknown>
  if (!isSessionId(answer.session)) return

  if (method === 'session.new') {
    noteRoot(answer.session, (params as { directory?: unknown } | null)?.directory)
    return
  }
  const record = answer.record
  const directory =
    method === 'session.open' && typeof record === 'object' && record !== null
      ? (record as { directory?: unknown }).directory
      : answer.directory
  noteRoot(answer.session, directory)
}

if (primary) app.whenReady().then(() => {
  if (!app.isPackaged && process.platform === 'darwin') app.dock?.setIcon(join(DEV_ICON_DIR, 'icon.png'))
  caffeinate = new Caffeinate(powerSaveBlocker)
  ipcMain.handle(REQUEST_CHANNEL, async (_event, method: unknown, params: unknown) => {
    if (typeof method !== 'string' || !ALLOWED.has(method)) {
      return { error: { code: 'bad_request', message: `not a permitted method: ${String(method)}` } }
    }
    if (!bridge) {
      return { error: { code: 'no_bridge', message: 'the agent is not running' } }
    }
    // A session's directory becomes the root the file helper is pinned to, so the renderer may
    // open one only in a folder it was given (TRUST-20), whatever shape the string it sends has.
    // A delete, a purge and an import name a directory too, and change what is kept for it, so they
    // are held to the same folders.
    if (method === 'session.new' || method === 'session.open' || method === 'session.delete' || method === 'session.purge' || method === 'session.import') {
      if (!mayOpenSessionIn((params as { directory?: unknown } | null)?.directory)) {
        return { error: { code: 'bad_request', message: 'that is not a folder this app offered' } }
      }
    }
    // A spend report that names no directory totals every project (CLI-37). One that names a
    // directory is held to the same folders.
    if (method === 'session.stats') {
      const directory = (params as { directory?: unknown } | null)?.directory
      if (directory !== undefined && directory !== null && !mayOpenSessionIn(directory)) {
        return { error: { code: 'bad_request', message: 'that is not a folder this app offered' } }
      }
    }
    // A rename by handle names no directory. One by directory and id rewrites a stored record there,
    // so it is held to the same folders as a delete.
    if (method === 'session.rename') {
      const directory = (params as { directory?: unknown } | null)?.directory
      if (directory !== undefined && directory !== null && !mayOpenSessionIn(directory)) {
        return { error: { code: 'bad_request', message: 'that is not a folder this app offered' } }
      }
    }
    // A bot's chat runs under the bot's own definition, so no other is picked there (ADDRESS-3).
    if (method === 'session.agent') {
      const refused = await refusedAgentPick(summonServices(), params)
      if (refused) return refused
    }
    // A bot's home is made when a conversation is started or reopened in it, not when the bots are listed.
    if (method === 'session.new' || method === 'session.open') {
      const directory = (params as { directory?: unknown } | null)?.directory
      const owner = (await bots()).find((each) => each.home === directory)
      if (owner && !ensureHome(owner)) {
        return { error: { code: 'bad_request', message: `could not make the folder for ${owner.name}` } }
      }
    }
    try {
      const session = (params as { session?: unknown } | null)?.session
      const ok = method === 'models.list'
        ? await listModels(rootForSession(typeof session === 'string' ? session : ''))
        // The level a checkout's settings name outranks a pick there (BACKEND-43), so the picker is
        // told about the folder its session works in, which the window names by session alone. The
        // handle goes too, so the bridge can name the level that session began with (CHATGPT-10).
        : method === 'effort.get'
          ? await bridge.request(method, typeof session === 'string'
            ? { directory: rootForSession(session), session }
            : { directory: rootForSession('') })
        // A recorded pick is outranked by settings naming a model (BACKEND-11), so the bridge ranks
        // it against the folder the session works in, which the window names by session alone.
        : method === 'model.set'
          ? await bridge.request(method, modelSetParams(params, rootForSession))
        : method === 'language.get'
          // The system's languages answer only where nothing else names one (LOCALE-8), and are
          // read here, since the window cannot ask the system and the bridge has no other way to.
          ? await bridge.request(method, { system: app.getPreferredSystemLanguages() })
          : await bridge.request(method, sanitised(method, params))
      // A sign-out changes what the pickers may list.
      if (method === 'accounts.signOut') modelListing = null
      // The directories the agent reports are folders somebody opened, and the window draws them
      // as group headings it can open a new session under.
      if (method === 'session.list') {
        const listed = (ok as { sessions?: unknown } | null)?.sessions
        if (Array.isArray(listed)) offerDirectories(listed.map((row) => (row as { directory?: unknown } | null)?.directory))
      }
      // Opening a session is the other way a project becomes recent, and this handler is
      // already the choke point that sees it. Reading one field it is forwarding anyway is
      // a smaller thing than a channel that would let the renderer write the list itself.
      // A bot's home folder is not a project, so it is kept off the list.
      if (method === 'session.open' || method === 'session.new') {
        const directory = (params as { directory?: unknown } | null)?.directory
        if (isProjectPath(directory) && !(await bots()).some((each) => each.home === directory) && noteProject(directory)) rebuildMenu()
      }
      // A fork is the one call whose *answer* is worth writing down: which session it made and
      // which one it came out of. Read off the agent's reply and never off `params`, so the
      // renderer cannot compose a lineage it was not given — the same promise the recents list
      // makes one line up.
      if (method === 'session.fork') {
        const fork = parseForkResult(ok)
        if (fork) {
          noteFork(fork)
          if (noteProject(fork.child.directory)) rebuildMenu()
        }
      }
      // Which directory each live session is working in, for the file tree in the context
      // column. Recorded at this one choke point because it is the only place that sees both
      // halves at once, and read off the *answer* wherever the answer carries it — the handle
      // always, the directory for an opened or forked session — so a root the tree can browse is
      // one the agent confirmed rather than one the renderer asserted. See `files.ts`.
      noteOpenedRoot(method, params, ok)
      // The folders open beside a session's project, which the tree may browse until one is
      // closed: read off the agent's list, and never off what the window sent. A yes to a folder
      // question opens one, and an opened session's answer lists the ones it has.
      noteAnsweredFolders(method, params, ok)
      // The agent has removed these records, so what this app kept about them goes too. The
      // coordinates are the ones the agent confirmed deleting, among the ones the window named.
      for (const { directory, id } of deletedConversations(method, params, ok)) {
        removeConversation(conversationKey(directory, id))
        forgetFork({ directory, id })
        await forgetBotConversation(directory, id).catch(noteBotsFailure)
        forgetSummons({ directory, id })
      }
      if (method === 'session.close') {
        const closing = (params as { session?: unknown } | null)?.session
        if (isSessionId(closing)) {
          forgetRoot(closing)
          forgetDrops(closing)
          forgetPastes(closing)
          botHandles.delete(closing)
          summoning.abandon(closing)
          // A session being released takes any turn of its with it, this app's own included.
          consolidating.delete(closing)
          owedCarryOver.delete(closing)
        }
      }
      return { ok }
    } catch (error) {
      if (error instanceof SendRefused) {
        return { error: { code: 'bad_request', message: error.message } }
      }
      if (error instanceof BridgeError) {
        return { error: { code: error.code, message: error.message } }
      }
      return { error: { code: 'internal', message: String(error) } }
    }
  })

  /**
   * Write the conversation to a file the user picks.
   *
   * Note what this does not touch: `ALLOWED` above. An export reaches no agent method — it
   * is made entirely of things the window already had — so the list of things the renderer
   * may ask the agent to do is exactly as long as it was. Anyone checking whether this
   * feature widened the app's reach should find that it did not.
   *
   * The renderer sends turns; this composes the file. See `shared/export.ts` for why that
   * way round.
   */
  ipcMain.handle('bravebot:export', async (_event, value: unknown): Promise<ExportOutcome> => {
    const request = parseExportRequest(value)
    // Deliberately does not echo what arrived. A message about a malformed export is for
    // the person, and the payload is the one thing they cannot act on.
    if (!request) {
      return { status: 'failed', message: 'that is not a conversation this build can export' }
    }
    if (!window) return { status: 'failed', message: 'there is no window to ask in' }

    // Stamped here rather than sent from the renderer: one fewer value crossing, and the
    // process that writes the file is the one with an opinion about when it was written.
    const at = Date.now()
    const result = await dialog.showSaveDialog(window, {
      title: 'Export session',
      defaultPath: join(
        app.getPath('documents'),
        suggestedFilename(request.document.title, request.format),
      ),
      filters: [FILTERS[request.format]],
      properties: ['createDirectory'],
    })
    // A cancelled sheet is not a failure and says nothing on screen.
    if (result.canceled || !result.filePath) return { status: 'cancelled' }

    const target = withExtension(result.filePath, request.format)
    try {
      if (request.format === 'pdf') {
        writeFileSync(target, await printToPdf(request.document, at))
      } else {
        const text =
          request.format === 'md'
            ? toMarkdown(request.document, at)
            : toPlainText(request.document, at)
        writeFileSync(target, text, 'utf8')
      }
      return { status: 'saved', where: target }
    } catch (error) {
      // Unlike a layout that cannot be written, this one is worth saying out loud: somebody
      // asked for a file and does not have one.
      return { status: 'failed', message: String(error) }
    }
  })

  // The bug report (DIAG-9) and the two pages (UPDATE-12). No channel takes text, a URL or a path
  // from the window; see `bug-report.ts`.
  ipcMain.handle('bravebot:bug-report:compose', () => composeReport(askBridge))
  ipcMain.handle('bravebot:bug-report:save', () => saveReport(window, askBridge))
  ipcMain.handle('bravebot:bug-report:show-log', () => showLog(askBridge))
  ipcMain.handle('bravebot:open-page', (_event, name: unknown) => openPage(name))

  // What the window remembers between launches: the column widths and folds, how the session
  // list is arranged.
  //
  // A file rather than `localStorage`, because the renderer is loaded from `file://` and
  // Chromium does not keep storage for that origin across launches — writes work for the
  // life of the window and are gone by the next one. Measured, not assumed. `state.ts` owns
  // that file and replaces one key per write, so a preference crossing here cannot disturb
  // another one, and the two lists in it that the renderer may read have no channel that
  // writes them.
  //
  // The renderer is ours, but this still validates what it sends: the value is written to
  // disk and read back on the next launch, so a bad write would be a bug that outlives the
  // session that caused it. One validator per shape is the whole of the judgement, on the way
  // in and on the way out — so what lands on disk is the parsed value and never the object
  // the renderer happened to pass.

  ipcMain.handle('bravebot:experience:read', () => readExperience())
  ipcMain.handle('bravebot:experience:write', (_event, key: unknown, value: unknown) => writeExperience(key, value))
  ipcMain.handle('bravebot:layout:read', () => readState().layout)

  ipcMain.handle('bravebot:layout:write', (_event, value: unknown) => {
    const layout = parseLayout(value)
    if (!layout) return
    putLayout(layout)
  })

  ipcMain.handle('bravebot:panels:read', () => readState().hidden)

  ipcMain.handle('bravebot:panels:write', (_event, value: unknown) => putHidden(parseHidden(value)))

  ipcMain.handle('bravebot:view:read', () => readState().view)

  ipcMain.handle('bravebot:view:write', (_event, value: unknown) => putView(parseView(value)))

  // The bots. Three channels rather than the usual read-and-write pair, and the extra one is the
  // point of the arrangement: a bot's turn cannot go through `bravebot:request` above, because a
  // bot needs `files` and `dropped` on `turn.send` and `sanitised` removes those from anything a
  // window sends. So the window names a *bot*, and this process — which holds the definitions and
  // composes every path from a slug it has judged — names the files.
  //
  // The split inside `bravebot:bots:write` is the same idea one field down. The form fields and
  // a creation seed cross freely; the session id, the compaction watermark and the
  // two figures that decide when a bot is reminded to write are reports of what the agent did, are
  // taken off its answers and off the filesystem below, and have no way in from here.

  // A bot's home and the folders it has worked in are offered as the recents are: this process
  // composed them, so a window may open a session there. Whether a bot's turn may run there is
  // still `worksIn`'s, in `sendBotTurn`.
  ipcMain.handle('bravebot:bots:read', async () => {
    const all = await bots()
    for (const each of all) offerDirectories(botFolders(each))
    return all
  })

  ipcMain.handle('bravebot:bots:problem', () => botsProblem())

  ipcMain.handle('bravebot:bots:model', async (_event, slug: unknown, model: unknown) => {
    const held = await bot(slug)
    if (!held || !isBotModel(model)) return null
    return saveBotModel(held, model, bridge ? (method, params) => bridge!.request(method, params) : null)
  })

  // The window names a bot and a selection; the definition is the row's, so no window chooses which
  // file is read or rewritten.
  ipcMain.handle('bravebot:bots:servers:read', async (_event, slug: unknown) => {
    const held = await bot(slug)
    if (!held) return null
    return readBotServers(held, bridge ? (method, params) => bridge!.request(method, params) : null)
  })

  ipcMain.handle('bravebot:bots:servers:write', async (_event, slug: unknown, servers: unknown) => {
    const held = await bot(slug)
    if (!held || !isServerSelection(servers)) return null
    return saveBotServers(held, servers, bridge ? (method, params) => bridge!.request(method, params) : null)
  })

  ipcMain.handle('bravebot:bots:write', async (_event, value: unknown) => {
    // Composed in `bots.ts` and not here, because the folder a new bot is pinned to is the one
    // field on this channel that decides where files land, and the check that it is a folder
    // somebody opened belongs beside the code that writes there.
    // Making a bot writes its definition to `~/.bravebot/agents` (MEMORY-8), and editing one
    // rewrites the fields the form shows (MEMORY-9). This process writes nothing there itself; the
    // agent does, and `saveFormBot` keeps the name it answers with. Saves run one at a time.
    const next = await saveForm(value, bridge ? (method, params) => bridge!.request(method, params) : null)
    if (!next) return null
    ensureHome(next)
    offerDirectories(botFolders(next))
    return next
  })

  // Archiving is the ordinary way a bot leaves the list, and it is not a removal at all: the
  // definition stays exactly as it was, which is what lets the same session, the same memory and
  // the same face come back together when somebody brings it out again.
  ipcMain.handle('bravebot:bots:retire', async (_event, slug: unknown, retired: unknown) => {
    if (typeof retired !== 'boolean') return null
    return retireBot(slug, retired)
  })

  ipcMain.handle('bravebot:bots:remove', async (_event, slug: unknown) => {
    const held = await bot(slug)
    if (!held) return null
    if ([...botHandles].some(([handle, owner]) => owner === held.slug && runningHandles.has(handle))) throw new Error('Stop this bot’s running conversations before deleting it.')
    // The definition and app-owned memory copies go. Its session is a session like any other and stays
    // in the agent's own store, and its memory is a file in somebody's checkout that this app did
    // not put there on its own account. Deleting either would make a bot's removal a destructive
    // act, which is not what removing a row from a list looks like.
    //
    // What it *does* take is the thread tying those pieces together — the slug that names the
    // memory file, the seed the face is drawn from, the id of the session. So this is no longer
    // the first thing offered: the window puts a bot in the archive, and only offers this from
    // there, a second deliberate step. The guarantee is the interface's rather than this
    // channel's, and it stays that way on purpose — the demo tears its own bots down through
    // here, and a bot made by a script is a bot a script should be able to take away.
    await removeBot(held.slug)
    await removeMemoryHistory(held.slug)
    return held.slug
  })

  // Each names a folder, which is checked against the folders this process recorded for the bot.
  const botRunning = (slug: unknown) => [...botHandles].some(([handle, owner]) => owner === slug && runningHandles.has(handle))
  ipcMain.handle('bravebot:bots:memory', async (_event, slug: unknown, directory: unknown) => {
    if (!botRunning(slug)) await tidyMemory(slug, directory)
    return memory(slug, directory)
  })
  ipcMain.handle('bravebot:bots:memory-history', (_event, slug: unknown, directory: unknown) => memoryHistory(slug, directory))
  ipcMain.handle('bravebot:bots:edit-memory', async (_event, slug: unknown, directory: unknown, text: unknown, expected: unknown) => {
    if (botRunning(slug)) throw new Error('Stop this bot’s running conversations before editing its memory.')
    return editMemory(slug, directory, text, expected)
  })

  // Asked for when the window finds a bot pointing at a session the agent no longer lists. What it
  // becomes is not the window's to say — see `releaseBotSession`.
  ipcMain.handle('bravebot:bots:release', (_event, slug: unknown) => releaseBotSession(slug))

  /**
   * Send a turn as a bot.
   *
   * `grounded` is the window's claim that this turn is the one that has to carry the briefing —
   * the first of a session, or the first since a compaction. It decides how much is attached and
   * nothing else; it cannot name what is attached, which is the whole reason this channel exists.
   */
  ipcMain.handle(
    'bravebot:bots:send',
    async (_event, value: unknown): Promise<Answer> => {
      if (typeof value !== 'object' || value === null) {
        return { error: { code: 'bad_request', message: 'not a request' } }
      }
      const { session, slug, prompt, shown, grounded, model, attachments, drops, pastes } = value as Record<string, unknown>
      if (!isSessionId(session) || typeof prompt !== 'string') {
        return { error: { code: 'bad_request', message: 'not a request' } }
      }
      if (model !== undefined && model !== null && typeof model !== 'string') {
        return { error: { code: 'bad_request', message: 'invalid model' } }
      }
      const held = await bot(slug)
      if (!held) return { error: { code: 'no_such_bot', message: 'no bot by that name' } }
      // Said separately from the line above rather than folded into it. A bot that has been put
      // away is not a bot that does not exist, and a refusal that named the wrong reason would
      // send whoever read it looking for a bot that is sitting in the archive. No window offers
      // this — an archived bot has no row that sends — but the channel should not lean on that.
      if (held.retired !== 0) {
        return { error: { code: 'bot_archived', message: 'that bot is archived' } }
      }

      // The window's claim is that the briefing is due; this may decide it is due when the window
      // did not. It is never the other way round — a window saying "grounded" is answering a
      // question about *its* session, which this process cannot see, so that answer stands.
      const nudge = grounded !== true && nudgeDue(held)
      if (nudge) await recorded(noteBotNudged(held.slug))
      return sendBotTurn(session, held, prompt, {
        grounded: grounded === true || nudge,
        nudge,
        model: model as string | null | undefined,
        attachments,
        staged: { drops, pastes },
        shown,
      })
    },
  )

  /**
   * Send one turn addressed to a bot a person picked in the composer (MEMORY-14), in a project's
   * chat or in another bot's conversation. The window names the bot; this process names its
   * definition. See `sendSummonedTurn` in `summon-turn.ts`.
   */
  ipcMain.handle(
    'bravebot:bots:summon',
    async (_event, value: unknown): Promise<Answer> => {
      if (typeof value !== 'object' || value === null) {
        return { error: { code: 'bad_request', message: 'not a request' } }
      }
      const { session, slug, prompt, shown, model, attachments, drops, pastes } = value as Record<string, unknown>
      if (!isSessionId(session) || typeof prompt !== 'string') {
        return { error: { code: 'bad_request', message: 'not a request' } }
      }
      if (model !== undefined && model !== null && typeof model !== 'string') {
        return { error: { code: 'bad_request', message: 'invalid model' } }
      }
      const held = await bot(slug)
      if (!held) return { error: { code: 'no_such_bot', message: 'no bot by that name' } }
      if (held.retired !== 0) return { error: { code: 'bot_archived', message: 'that bot is archived' } }
      return summonedTurn(session, held, prompt, {
        model: model as string | null | undefined,
        attachments,
        staged: { drops, pastes },
        shown,
      })
    },
  )

  /**
   * Send one turn addressed to a definition a person picked from the composer's `@` list
   * (ADDRESS-3). The window names the definition; this process checks it against the definitions
   * the bridge resolves for the session. See `sendAddressedTurn` in `addressing.ts`.
   */
  ipcMain.handle(
    'bravebot:definitions:address',
    async (_event, value: unknown): Promise<Answer> => {
      if (typeof value !== 'object' || value === null) {
        return { error: { code: 'bad_request', message: 'not a request' } }
      }
      const { session, name, prompt, shown, model, attachments, drops, pastes } = value as Record<string, unknown>
      if (!isSessionId(session) || typeof prompt !== 'string') {
        return { error: { code: 'bad_request', message: 'not a request' } }
      }
      if (model !== undefined && model !== null && typeof model !== 'string') {
        return { error: { code: 'bad_request', message: 'invalid model' } }
      }
      return addressedTurn(session, name, prompt, {
        model: model as string | null | undefined,
        attachments,
        staged: { drops, pastes },
        shown,
      })
    },
  )

  ipcMain.handle('bravebot:summons:read', () => summons())

  // Appearance: System / Light / Dark. The name is a key in the same file as the columns;
  // Electron's nativeTheme is told so scrollbars and vibrancy follow the page.

  ipcMain.handle('bravebot:theme:read', () => ({
    chosen: parseAppearance(readState().theme),
  }))

  ipcMain.handle('bravebot:theme:write', (_event, value: unknown) => {
    const appearance = parseAppearance(value)
    putTheme(appearance)
    applyNativeAppearance(appearance)
    tell('bravebot:theme:changed', { chosen: appearance })
  })

  // The window's language is chosen once, before its first paint, so a new one takes a new start.
  ipcMain.handle('bravebot:app:relaunch', () => relaunchUnlessRunning(runningHandles, app))

  // The diagnostic log level of the running agent (DIAG-11). `diagnostic_log.set` is not in
  // `ALLOWED`: the bridge keeps the level it sets, so an agent started again gets the same one,
  // and this process keeps it for the bridge of a window made later in this app run.
  ipcMain.handle('bravebot:diagnostic-log:set-level', async (_event, level: unknown) => {
    if (!bridge) throw new BridgeError('no_bridge', 'the agent is not running')
    const answer = await bridge.setLogLevel(level)
    // Kept only once the agent answered, as the bridge keeps it: the level the agent reports, so a
    // word the agent refused is never kept.
    diagnosticLogLevel = answer.level
    return answer
  })

  // Choosing a project is a native affair: the renderer cannot see the filesystem and
  // should not be handed a path it invented.
  ipcMain.handle('bravebot:settings:select', async (_event, clear: unknown) => {
    if (!bridge || !window) throw new Error('The agent is unavailable.')
    let path: string | null = null
    if (clear !== true) {
      const picked = await dialog.showOpenDialog(window, { title: 'Choose run settings', properties: ['openFile'], filters: [{ name: 'JSON settings', extensions: ['json'] }] })
      if (picked.canceled) return null
      path = picked.filePaths[0] ?? null
      if (!path) return null
    }
    const report = await bridge.selectSettings(path)
    selectedSettings = path
    modelListing = null
    return report
  })
  ipcMain.handle('bravebot:signIn', (event, way: unknown, id: unknown, session: unknown) =>
    signIn.request(event.sender, way, id ?? null, session))
  ipcMain.handle('bravebot:signIn:current', (event) => signIn.current(event.sender))
  ipcMain.handle('bravebot:signIn:cancel', (event, attempt: unknown) =>
    signIn.cancelFrom(event.sender, attempt))
  ipcMain.handle('bravebot:signIn:show', (event) => signIn.show(event.sender))
  handleSignInWindow(signIn)
  ipcMain.handle('bravebot:enterKey', (event, way: unknown, id: unknown, session: unknown) =>
    keyEntry.request(event.sender, way, id, session))
  ipcMain.handle('bravebot:enterKey:current', (event) => keyEntry.current(event.sender))
  ipcMain.handle('bravebot:enterKey:show', (event) => keyEntry.show(event.sender))
  handleKeyWindow(keyEntry)
  const agentHome = async () => {
    const info = await bridge?.request<{ home: string | null }>('agent.info')
    if (!info?.home) throw new Error('The agent state directory is unavailable.')
    return info.home
  }
  // Saving only. The renderer reads the file through the agent's own `hooks.inspect`, so nothing
  // here reads or interprets it.
  ipcMain.handle('bravebot:hooks:save', async (_event, text: unknown, expected: unknown) => {
    if (typeof text !== 'string' || (expected !== null && typeof expected !== 'string')) throw new Error('Invalid hooks document.')
    return saveHooks(await agentHome(), text, expected)
  })

  ipcMain.handle('bravebot:choose-directory', async () => {
    if (!window) return null
    // The dialog itself is `opened.ts`'s, which remembers what it handed over: a folder a window
    // may later name is one that came back from here.
    const directory = await chooseDirectory(window)
    // Recorded here, where a real directory has just been chosen, rather than being taken
    // from the renderer later.
    if (directory && noteProject(directory)) rebuildMenu()
    return directory
  })

  /** The projects opened before, newest first. Read-only on purpose. */
  ipcMain.handle('bravebot:recents:read', () => {
    const found = recents()
    offerDirectories(found)
    return found
  })

  /** Which session came out of which. Read-only for the same reason the recents list is. */
  ipcMain.handle('bravebot:forks:read', () => forks())

  // Looking at the folder a session is working in.
  //
  // The pair that crosses is a session handle and a path relative to that session's directory,
  // and both are refused here before anything becomes a syscall. The roots are the main process's
  // own record of what the agent answered, so there is no channel on which the renderer can name a
  // folder — the promise `choose-directory` makes, kept for a second feature. `files.ts` has the
  // resolution and the reason a lexical check is only half of it.
  //
  // Note what this does not touch: `ALLOWED` above. The tree reaches no agent method, so the list
  // of things the renderer may ask the agent to do is exactly as long as it was.
  //
  // A path may instead be relative to a folder the session has open beside its project, named by
  // `folder` exactly as the agent listed it. `files.ts` answers only for a folder the agent's last
  // list had, so a folder closed is one the tree can no longer read.
  ipcMain.handle('bravebot:files:preview', (_event, session: unknown, path: unknown, folder?: unknown) => {
    return typeof session === 'string' && isSubpath(path) ? preview(session, path, folder) : null
  })
  // Files a person dropped, from the preload and nowhere else. The page has no way to call this:
  // the preload exposes no function that reaches it, and calls it only with paths it took from a
  // drop event the browser marked trusted. Only the app window's own top frame is answered.
  ipcMain.handle('bravebot:drops:stage', (event, session: unknown, paths: unknown) => {
    if (!window || event.senderFrame !== window.webContents.mainFrame) return []
    return stageDrops(session, paths, async (files) => {
      if (!bridge) throw new Error('the agent is not running')
      return bridge.request('drops.classify', { files })
    })
  })
  // A picture a person pasted, from the preload and nowhere else, on a paste the browser marked
  // trusted. What is granted is what this process reads off the clipboard now, never bytes that
  // crossed from the window, which says only which session the composer belongs to.
  ipcMain.handle('bravebot:pastes:stage', async (event, session: unknown) => {
    if (!window || event.senderFrame !== window.webContents.mainFrame) return null
    return stagePaste(session, await clipboardPng(), async (bytes) => {
      if (!bridge) throw new Error('the agent is not running')
      return bridge.request('pastes.check', { bytes })
    }, async (data) => {
      if (!bridge) throw new Error('the agent is not running')
      return bridge.request('pastes.scale', { data })
    })
  })
  // Pasted text, with the characters that draw as nothing removed by the bridge (PASTE-10).
  ipcMain.handle('bravebot:pastes:clean', (event, session: unknown, text: unknown) => {
    if (!window || event.senderFrame !== window.webContents.mainFrame) return null
    return cleanPaste(session, text, async (raw) => {
      if (!bridge) throw new Error('the agent is not running')
      return bridge.request('pastes.clean', { text: raw })
    })
  })
  ipcMain.handle('bravebot:files:choose-attachments', (_event, session: unknown) => {
    if (!window || typeof session !== 'string') throw new Error('No active project.')
    return chooseAttachments(window, session)
  })
  // Open a folder beside a session's project, as `/add-dir` does (TRUST-9). The folder is the one
  // the native picker returns, and the agent decides whether it may be opened; null when the
  // person picked nothing.
  ipcMain.handle('bravebot:folders:add', async (_event, session: unknown) => {
    if (!window || !isSessionId(session)) return { error: { code: 'bad_request', message: 'No active project.' } }
    try {
      return await chooseFolder(window, session, async (path) => {
        if (!bridge) throw new BridgeError('no_bridge', 'the agent is not running')
        return bridge.request('session.folders.add', { session, path })
      })
    } catch (error) {
      if (error instanceof BridgeError) return { error: { code: error.code, message: error.message } }
      return { error: { code: 'internal', message: String(error) } }
    }
  })
  // Install a plugin from a folder on this machine (PLUGIN-1). The folder is the one the native
  // picker returned, so it is an absolute path the window did not name. The agent stages it and
  // puts the install question as `plugins.question`. Null when the person picked nothing;
  // otherwise the agent's answer to `plugins.add` (the job) or its refusal. Only the app window's
  // own top frame is answered.
  ipcMain.handle('bravebot:plugins:choose-folder', async (event) => {
    if (!window || event.senderFrame !== window.webContents.mainFrame) return { error: { code: 'bad_request', message: 'The window is not open.' } }
    const selected = await dialog.showOpenDialog(window, {
      title: 'Choose a plugin folder to install',
      message: 'Everything the plugin offers is shown to you before anything is installed.',
      properties: ['openDirectory'],
    })
    const path = selected.canceled ? undefined : selected.filePaths[0]
    if (!path) return null
    try {
      if (!bridge) throw new BridgeError('no_bridge', 'the agent is not running')
      return { ok: await bridge.request('plugins.add', { source: path }) }
    } catch (error) {
      if (error instanceof BridgeError) return { error: { code: error.code, message: error.message } }
      return { error: { code: 'internal', message: String(error) } }
    }
  })
  ipcMain.handle('bravebot:files:search', (_event, session: unknown, query: unknown, hidden: unknown, folder?: unknown) => {
    return typeof session === 'string' && typeof query === 'string' && query.length < 1000 ? search(session, query, hidden === true, folder) : { paths: [], incomplete: true }
  })
  ipcMain.handle('bravebot:files:list', (_event, session: unknown, path: unknown, folder?: unknown) => {
    if (!isSessionId(session) || !isSubpath(path)) return null
    return list(session, path, folder)
  })

  ipcMain.handle('bravebot:files:open', async (_event, session: unknown, path: unknown, folder?: unknown) => {
    if (!isSessionId(session) || !isSubpath(path)) {
      // Deliberately not an echo of what arrived, the way the export refusal is not: the message
      // is for the person, and the payload is the one thing they cannot act on.
      return { status: 'failed', message: 'that is not a file in this project' }
    }
    return openInApp(session, path, window, folder)
  })

  // What the window can currently do, so the menu can grey what it cannot. The renderer is
  // the only thing that knows this, and it says so rather than being asked: a menu that has
  // to poll would be a second copy of the transcript's state, arriving late.
  // The page saying it failed. Only the app window's own top frame is heard, and what it says is
  // cut down to the fields the agent reads before it is forwarded.
  ipcMain.on('bravebot:fault', (event, report: unknown) => {
    if (window && event.senderFrame === window.webContents.mainFrame) reportFault(report)
  })
  ipcMain.on('bravebot:window:reload', (event) => {
    if (window && event.senderFrame === window.webContents.mainFrame) window.webContents.reload()
  })
  app.on('child-process-gone', (_event, details) =>
    reportFault({ kind: 'child_gone', process: details.type, reason: details.reason, exit: details.exitCode }))

  ipcMain.on('bravebot:menu:state', (event, value: unknown) => {
    // Only the current window's own top frame is heard, so a message from a window that has
    // closed cannot enable items after the menu was reset.
    if (!window || event.senderFrame !== window.webContents.mainFrame) return
    const state = parseWindowState(value)
    if (!state) return
    refreshMenu(state)
    caffeinate?.setEnabled(state.caffeinated)
  })

  // The agreement is `/caffeinate`'s, in the agent's state directory, so either one asks once.
  ipcMain.handle('bravebot:caffeinate:confirmed', async () => {
    if (!caffeinate?.isConfirmed && bridge) {
      const read = await bridge.request<{ confirmed: boolean }>('caffeinate.confirmed')
      if (read.confirmed) caffeinate?.confirm()
    }
    return caffeinate?.isConfirmed ?? false
  })
  ipcMain.handle('bravebot:caffeinate:confirm', async () => {
    await bridge?.request('caffeinate.confirm')
    caffeinate?.confirm()
  })

  // Which sessions have lines waiting in the window's queue, for the loop clock to hold back
  // (LOOP-6). Only the current window's own top frame is heard.
  ipcMain.on('bravebot:loops:held', (event, value: unknown) => {
    if (!window || event.senderFrame !== window.webContents.mainFrame) return
    const held = heldSessions(value)
    if (held) queuedSessions = held
  })

  // A right-click on something in the window. The reference is validated rather than
  // trusted: it decides which menu is built, and an unrecognised one gets no menu at all.
  ipcMain.on('bravebot:menu:popup', (_event, value: unknown) => {
    const reference = parseContextRef(value)
    if (reference) popupContext(reference)
  })

  // The page has subscribed to commands. Carries nothing: the menu delivers a command it held
  // itself, so the page cannot choose which one runs.
  ipcMain.on('bravebot:commands:ready', (event) => {
    if (window && event.senderFrame === window.webContents.mainFrame) commandsReady()
  })

  useWindowOpener(createWindow)
  createWindow()

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow()
  })
})

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') app.quit()
})

/**
 * Closing stdin tells the agent the front-end has gone, which refuses anything waiting on
 * an approval. Doing it here rather than letting the process die means the refusal is
 * deliberate rather than a consequence of a dropped pipe.
 */
app.on('before-quit', () => {
  caffeinate?.release()
  signIn.abandon()
  keyEntry.abandon()
  bridge?.dispose()
  bridge = null
})
