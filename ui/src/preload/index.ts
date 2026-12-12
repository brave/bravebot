/**
 * The only thing the renderer can reach.
 *
 * A handful of functions and two subscriptions. No child processes, no IPC surface beyond this: the
 * renderer asks the main process to call a named method, and the main process decides whether that
 * is a method at all. Nor any filesystem, with one measured exception below — the tree in the
 * context column can list a directory of the folder its own session is working in, and ask the
 * system to open a file there, naming both by a path relative to a root only the main process
 * holds. It cannot name a folder, and nothing here reads a file's contents.
 *
 * The layout and view pairs are the only things here that are not about the agent — they store
 * where the columns were and how the session list is arranged, and the main process checks that
 * that is all they are.
 *
 * The appearance pair belongs with them: System / Light / Dark is a fact about this
 * window, kept in the same file as the columns. What crosses is a name and never a colour.
 */

import { contextBridge, ipcRenderer, webUtils, type IpcRendererEvent } from 'electron'
import { REQUEST_CHANNEL } from '../shared/channels'
import type { BridgeEvent, BridgeFailure } from '../shared/protocol'
import type { StoredLayout } from '../shared/layout'
import type { PanelName } from '../shared/state'
import type { StoredView } from '../shared/view'
import type { CommandId, ContextCommandId, ContextRef, WindowState } from '../shared/commands'
import type { ExportOutcome, ExportRequest } from '../shared/export'
import type { Fork } from '../shared/forks'
import type { Bot, BotServers } from '../shared/bots'
import type { Summon } from '../shared/summons'
import type { Listing, OpenOutcome, FilePreview, FileSearch, FileAttachment } from '../shared/files'
import type { Appearance } from '../shared/theme'
import type { Experience } from '../shared/experience'
import type { PageFault } from '../shared/window-fault'
import type { Drop, DropOutcome } from '../shared/drops'
import type { Paste, PasteOutcome } from '../shared/pastes'
import type { Composed, SaveOutcome } from '../shared/bug-report'
import type { PageName } from '../shared/update'
import type { Attempt, KeyAnswer, KeyNotice, KeyWay, SignInAnswer, SignInCurrent, SignInNotice, SignInWay } from '../shared/accounts'

/** The appearance in force: System, Light, or Dark. */
export interface ThemeState {
  chosen: Appearance
}

export interface Answer<T> {
  ok?: T
  error?: BridgeFailure
}

/**
 * Files dropped on the window.
 *
 * Handled here, in the preload's isolated world, rather than by the page, because a dropped file is
 * the one path the agent may read from anywhere on the disk (DROP-1, DROP-3). The page can neither
 * call `webUtils` nor make an event the browser marks trusted, so the paths sent on below came from a
 * person's drag and from nothing the page or a model could say. The page is told an id and a name
 * per file, never the path.
 *
 * Every file drag is cancelled here so that a file dropped anywhere never navigates the window.
 * Only a drop inside an element carrying `data-drop-session` is taken, and the session it names is
 * the one the files are granted to: the page can choose which of its sessions a drop goes to, which
 * is a choice it already makes when it sends, and it cannot choose what was dropped.
 */
const dropListeners = new Set<(drop: Drop) => void>()
const carriesFiles = (event: DragEvent): boolean => event.dataTransfer?.types.includes('Files') === true
const zoneOf = (event: DragEvent): HTMLElement | null =>
  event.target instanceof Element ? event.target.closest<HTMLElement>('[data-drop-session]') : null

window.addEventListener('dragover', (event) => {
  if (!carriesFiles(event)) return
  event.preventDefault()
  event.dataTransfer!.dropEffect = event.isTrusted && zoneOf(event) ? 'copy' : 'none'
}, true)

window.addEventListener('drop', (event) => {
  if (!carriesFiles(event)) return
  event.preventDefault()
  if (!event.isTrusted) return
  const session = zoneOf(event)?.dataset.dropSession
  if (!session) return
  const files = [...event.dataTransfer!.files]
  const paths = files.map((file) => webUtils.getPathForFile(file))
  void (async () => {
    const outcomes = await ipcRenderer.invoke('bravebot:drops:stage', session, paths) as DropOutcome[]
    await Promise.all(outcomes.map(async (outcome, index) => {
      if (outcome.kind === 'staged' && outcome.file.kind === 'image') {
        const thumbnail = await thumbnailOf(files[index]!)
        if (thumbnail) outcome.file.thumbnail = thumbnail
      }
    }))
    for (const listener of dropListeners) listener({ session, outcomes })
  })()
}, true)

/**
 * Pictures pasted into the composer.
 *
 * Handled here rather than by the page for the reason a drop is: a pasted picture reaches the
 * planner as the person's own words (PASTE-2), so it may come only from a person's paste. Only a
 * paste event the browser marks trusted is looked at, and only inside an element carrying
 * `data-paste-session`. When the clipboard holds a picture, the picture wins over any text beside it
 * as in the terminal (PASTE-7), so the browser's own paste is cancelled and the main process is
 * asked to stage what is on the clipboard. It reads the clipboard itself: nothing here, and nothing
 * the page holds, carries the bytes. A paste of text alone is cancelled too, and its text, read
 * off the trusted event, is sent to the main process for the bridge's `pastes.clean` to remove the
 * characters that draw as nothing (PASTE-10). The page is told the cleaned text and inserts it. A
 * paste with neither a picture nor text, such as files copied in a file manager, is left to the
 * browser.
 */
const pasteListeners = new Set<(paste: Paste) => void>()
const carriesPicture = (event: ClipboardEvent): boolean =>
  [...(event.clipboardData?.items ?? [])].some((item) => item.kind === 'file' && item.type.startsWith('image/'))

window.addEventListener('paste', (event) => {
  if (!event.isTrusted) return
  const session = event.target instanceof Element
    ? event.target.closest<HTMLElement>('[data-paste-session]')?.dataset.pasteSession
    : undefined
  if (!session) return
  const picture = carriesPicture(event)
  const text = picture ? '' : event.clipboardData?.getData('text/plain') ?? ''
  if (!picture && text === '') return
  event.preventDefault()
  void (async () => {
    const outcome = picture
      ? await ipcRenderer.invoke('bravebot:pastes:stage', session) as PasteOutcome | null
      : await ipcRenderer.invoke('bravebot:pastes:clean', session, text) as PasteOutcome | null
    if (outcome) for (const listener of pasteListeners) listener({ session, outcome })
  })()
}, true)

/** Thumbnail height in CSS pixels, drawn at twice that for a Retina screen. */
const THUMBNAIL = 20

/**
 * A small picture of a dropped image, as a `data:` URL, or `undefined` if it will not decode.
 *
 * Decoded here, in the sandboxed renderer, rather than in the main process: a picture from anywhere
 * on the disk is somebody else's bytes, and the place to parse those is the process with the least
 * it can reach.
 */
async function thumbnailOf(file: File): Promise<string | undefined> {
  try {
    const bitmap = await createImageBitmap(file, { resizeHeight: THUMBNAIL * 2, resizeQuality: 'medium' })
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height)
    canvas.getContext('2d')!.drawImage(bitmap, 0, 0)
    bitmap.close()
    const blob = await canvas.convertToBlob({ type: 'image/png' })
    return await new Promise<string>((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(reader.result as string)
      reader.onerror = () => reject(reader.error)
      reader.readAsDataURL(blob)
    })
  } catch {
    return undefined
  }
}

const api = {
  /** Which system the window is on; the layout leaves room for the traffic lights on macOS only. */
  platform: process.platform,
  readExperience(): Promise<Experience> { return ipcRenderer.invoke('bravebot:experience:read') as Promise<Experience> },
  writeExperience(key: string, value: unknown): Promise<Experience> {
    return ipcRenderer.invoke('bravebot:experience:write', key, value) as Promise<Experience>
  },
  /** Call one of the agent's methods. Never throws; failures come back in `error`. */
  request<T>(method: string, params?: Record<string, unknown>): Promise<Answer<T>> {
    return ipcRenderer.invoke(REQUEST_CHANNEL, method, params ?? {}) as Promise<Answer<T>>
  },

  /**
   * The columns from last launch — their widths and which were folded shut — or `null` for
   * a window that has never been arranged.
   *
   * Kept by the main process rather than in `localStorage`: the renderer runs on a
   * `file://` origin, whose storage Chromium discards between launches.
   */
  readLayout(): Promise<StoredLayout | null> {
    return ipcRenderer.invoke('bravebot:layout:read') as Promise<StoredLayout | null>
  },

  /** Remember where the columns were. Best-effort; the caller does not wait or check. */
  writeLayout(layout: StoredLayout): void {
    void ipcRenderer.invoke('bravebot:layout:write', layout)
  },

  /** The context-column panels turned off last launch, in column order. Empty means every panel on. */
  readHiddenPanels(): Promise<PanelName[]> {
    return ipcRenderer.invoke('bravebot:panels:read') as Promise<PanelName[]>
  },

  /** Remember which context-column panels are turned off. Best-effort, as `writeLayout` is. */
  writeHiddenPanels(hidden: PanelName[]): void {
    void ipcRenderer.invoke('bravebot:panels:write', hidden)
  },

  /**
   * How the session list was arranged last launch — at the moment, whether it was grouped
   * by checkout. Never null: a column that has never been arranged is a flat one.
   *
   * Kept beside the layout and for the same measured reason, in a file of its own so that
   * one bad value cannot take the other down with it.
   */
  readView(): Promise<StoredView> {
    return ipcRenderer.invoke('bravebot:view:read') as Promise<StoredView>
  },

  /** Remember how the list was arranged. Best-effort; the caller does not wait or check. */
  writeView(view: StoredView): void {
    void ipcRenderer.invoke('bravebot:view:write', view)
  },

  /** The appearance in force. */
  readTheme(): Promise<ThemeState> {
    return ipcRenderer.invoke('bravebot:theme:read') as Promise<ThemeState>
  },

  /** Choose System / Light / Dark. Best-effort and unanswered, like `writeLayout`. */
  writeTheme(name: Appearance): void {
    void ipcRenderer.invoke('bravebot:theme:write', name)
  },

  /**
   * Start the app again, which is when a language chosen in Settings applies. False where a turn
   * is running, since quitting would refuse what it waits on and end it.
   */
  relaunch(): Promise<boolean> {
    return ipcRenderer.invoke('bravebot:app:relaunch') as Promise<boolean>
  },

  /**
   * Say that the page failed, so the agent can write it in the diagnostic log (DIAG-10). Nothing
   * comes back: the page cannot ask what was written.
   */
  reportFault(fault: PageFault): void {
    ipcRenderer.send('bravebot:fault', fault)
  },

  /**
   * Load the page again. The window refuses every navigation, so the page cannot do this itself,
   * and a packaged app has no menu item for it.
   */
  reloadWindow(): void {
    ipcRenderer.send('bravebot:window:reload')
  },

  /** Whether the person has agreed, once, to keep the computer awake during turns. */
  caffeinateConfirmed(): Promise<boolean> {
    return ipcRenderer.invoke('bravebot:caffeinate:confirmed') as Promise<boolean>
  },

  /** Remember that agreement. The main process holds nothing awake until it has. */
  confirmCaffeinate(): Promise<void> {
    return ipcRenderer.invoke('bravebot:caffeinate:confirm') as Promise<void>
  },

  /** Listen for appearance changes written through the main process. */
  onThemeChanged(listener: (state: ThemeState) => void): () => void {
    const handler = (_event: IpcRendererEvent, state: ThemeState) => listener(state)
    ipcRenderer.on('bravebot:theme:changed', handler)
    return () => ipcRenderer.off('bravebot:theme:changed', handler)
  },

  /**
   * The projects opened before, newest first.
   *
   * There is no write half, deliberately: the main process records these when it hands out
   * a directory, so this list is something the renderer can show but not forge an entry in.
   */
  readRecents(): Promise<string[]> {
    return ipcRenderer.invoke('bravebot:recents:read') as Promise<string[]>
  },

  /**
   * Which session came out of which, newest first.
   *
   * No write half either, and for the same reason: the main process writes a line here from
   * what the agent answered when a fork was made, so a lineage on screen is one that happened.
   */
  readForks(): Promise<Fork[]> {
    return ipcRenderer.invoke('bravebot:forks:read') as Promise<Fork[]>
  },

  /** The bots defined here, by slug. */
  readBots(): Promise<Bot[]> {
    return ipcRenderer.invoke('bravebot:bots:read') as Promise<Bot[]>
  },

  /** What is wrong with the bots as last read or written, with the path and the reason, or `null`. */
  readBotsProblem(): Promise<string | null> {
    return ipcRenderer.invoke('bravebot:bots:problem') as Promise<string | null>
  },

  /**
   * Define a bot, or change one that exists.
   *
   * The form fields and an optional creation avatar cross. The session id and compaction count
   * are both reports of what the *agent* did — the main process takes
   * them off its answers, the way it takes the fork lineage off one — so there is no way to claim
   * either from here. Neither is the slug: a name crosses, and the main process makes the thing
   * that becomes a filename out of it, so a path segment is never a string that arrived as one.
   */
  writeBotModel(slug: string, model: string): Promise<Bot | null> {
    return ipcRenderer.invoke('bravebot:bots:model', slug, model) as Promise<Bot | null>
  },

  readBotServers(slug: string): Promise<BotServers | null> {
    return ipcRenderer.invoke('bravebot:bots:servers:read', slug) as Promise<BotServers | null>
  },

  /** `null` removes the bot's `mcpServers:` line; a list (even empty) replaces it. */
  writeBotServers(slug: string, servers: string[] | null): Promise<BotServers | null> {
    return ipcRenderer.invoke('bravebot:bots:servers:write', slug, servers) as Promise<BotServers | null>
  },

  writeBot(bot: {
    slug?: string
    /** The preview seed, used only when creating a bot. */
    avatar?: string
    model?: string | null
    /** Required for a new bot. An existing bot keeps what is left out. */
    name?: string
    purpose?: string
  }): Promise<Bot | null> {
    return ipcRenderer.invoke('bravebot:bots:write', bot) as Promise<Bot | null>
  },

  /**
   * Put a bot away, or bring it back out.
   *
   * The ordinary way a bot leaves the list. Nothing about it changes but the one field: its
   * session, its memory and its face are all still its own, which is what makes bringing it back
   * a restoration rather than a rebuild. Ask for it; what the field becomes is not this side's to
   * say, the same arrangement `releaseBotSession` below has.
   */
  retireBot(slug: string, retired: boolean): Promise<Bot | null> {
    return ipcRenderer.invoke('bravebot:bots:retire', slug, retired) as Promise<Bot | null>
  },

  /**
   * Forget a bot's definition. Its session and its memory file are left where they are.
   *
   * The second step rather than the first, and only offered from the archive. What it takes is
   * the thread tying a bot's pieces together — the slug that names its memory file, the seed its
   * face is drawn from, the id of its session — so a bot made again afterwards is a different bot
   * with the same name. `retireBot` above is what a row leaving the list ordinarily means.
   */
  removeBot(slug: string): Promise<string | null> {
    return ipcRenderer.invoke('bravebot:bots:remove', slug) as Promise<string | null>
  },

  /**
   * What a bot's memory currently says, or `null` if it has none to read yet.
   *
   * The words, never the path. `directory` picks which of the bot's folders to read, and the main
   * process refuses any folder it has not recorded for that bot.
   */
  readBotMemory(slug: string, directory: string): Promise<string | null> {
    return ipcRenderer.invoke('bravebot:bots:memory', slug, directory) as Promise<string | null>
  },
  readMemoryHistory(slug: string, directory: string): Promise<{ at: number; text: string; source: 'agent' | 'user' }[]> {
    return ipcRenderer.invoke('bravebot:bots:memory-history', slug, directory) as Promise<{ at: number; text: string; source: 'agent' | 'user' }[]>
  },
  editBotMemory(slug: string, directory: string, text: string, expected: string | null): Promise<string> {
    return ipcRenderer.invoke('bravebot:bots:edit-memory', slug, directory, text, expected) as Promise<string>
  },

  /**
   * Let go of the session behind a bot, for a record the agent no longer has.
   *
   * Names a bot and nothing else: what its session becomes is decided over there, and the only
   * thing it can become is nothing.
   */
  releaseBotSession(slug: string): Promise<void> {
    return ipcRenderer.invoke('bravebot:bots:release', slug) as Promise<void>
  },

  /**
   * Send a turn as a bot.
   *
   * Separate from `request` above because a bot's turn carries files, and `turn.send` through that
   * channel has its file lists removed — a window that could name a file to read would be a window
   * that could have the planner read any file on the machine. So this names a *bot* and a moment:
   * `grounded` says whether this is the turn that has to carry the briefing, and the main process
   * decides what that means and which paths it is made of.
   */
  sendBotTurn(request: {
    session: string
    slug: string
    prompt: string
    shown?: string
    grounded: boolean
    model?: string | null
    attachments?: string[]
    drops?: string[]
    pastes?: string[]
  }): Promise<Answer<{ turn: number }>> {
    return ipcRenderer.invoke('bravebot:bots:send', request) as Promise<Answer<{ turn: number }>>
  },

  /**
   * Send one turn addressed to a bot a person picked in the composer (MEMORY-14).
   *
   * Names the bot and the session. The main process names the bot's definition, and the turn runs
   * where the session runs.
   */
  summonBot(request: {
    session: string
    slug: string
    prompt: string
    shown?: string
    model?: string | null
    attachments?: string[]
    drops?: string[]
    pastes?: string[]
  }): Promise<Answer<{ turn: number }>> {
    return ipcRenderer.invoke('bravebot:bots:summon', request) as Promise<Answer<{ turn: number }>>
  },

  /**
   * Send one turn addressed to a definition a person picked from the composer's `@` list
   * (ADDRESS-3).
   *
   * Names the definition and the session. The main process checks the name against the
   * definitions the agent resolves for the session before it sends.
   */
  addressDefinition(request: {
    session: string
    name: string
    prompt: string
    shown?: string
    model?: string | null
    attachments?: string[]
    drops?: string[]
    pastes?: string[]
  }): Promise<Answer<{ turn: number }>> {
    return ipcRenderer.invoke('bravebot:definitions:address', request) as Promise<Answer<{ turn: number }>>
  },

  /**
   * Which bot answered which summoned turn, newest first. No write half: the main process writes
   * a line when a summoned turn ends, from the pick and from what the agent answered.
   */
  readSummons(): Promise<Summon[]> {
    return ipcRenderer.invoke('bravebot:summons:read') as Promise<Summon[]>
  },

  /**
   * One directory of the folder a session is working in, or `null` for anything it may not see.
   *
   * A session handle and a path *relative* to that session's directory — never a path. The main
   * process holds the roots, learned from what the agent answered when the session was opened, so
   * this cannot name a folder no session of this window is running in. That is the same promise
   * `chooseDirectory` below makes, and the reason there is no `readDirectory(path)` here.
   *
   * Names and kinds only. Nothing on this bridge reads a file's contents, so it adds no way for
   * something the agent was refused to reach the renderer regardless.
   */
  //
  // `folder`, where given, is one of the folders the session has open beside its project, exactly
  // as `session.folders.list` answered it, and `path` is relative to that folder instead.
  listFiles(session: string, path: string, folder?: string): Promise<Listing | null> {
    return ipcRenderer.invoke('bravebot:files:list', session, path, folder) as Promise<Listing | null>
  },
  previewFile(session: string, path: string, folder?: string): Promise<FilePreview | null> {
    return ipcRenderer.invoke('bravebot:files:preview', session, path, folder) as Promise<FilePreview | null>
  },
  /**
   * Ask the person for a folder to open beside the session's project, natively, and ask the agent
   * to open it (TRUST-9). `null` when nothing was picked; otherwise the agent's answer to
   * `session.folders.add` or its refusal. There is no way to name the folder from here.
   */
  addFolder(session: string): Promise<null | { ok: unknown } | { error: { code: string; message: string } }> {
    return ipcRenderer.invoke('bravebot:folders:add', session) as Promise<null | { ok: unknown } | { error: { code: string; message: string } }>
  },
  /**
   * Ask the person for a plugin folder, natively, and ask the agent to install it (PLUGIN-1).
   * `null` when nothing was picked; otherwise the agent's answer to `plugins.add`, `{ job }`, or its
   * refusal. The job's questions and end arrive through `onEvent` as `plugins.question` and
   * `plugins.ended`. There is no way to name the folder from here.
   */
  choosePluginFolder(): Promise<null | { ok: unknown } | { error: { code: string; message: string } }> {
    return ipcRenderer.invoke('bravebot:plugins:choose-folder') as Promise<null | { ok: unknown } | { error: { code: string; message: string } }>
  },
  chooseAttachments(session: string): Promise<FileAttachment[]> {
    return ipcRenderer.invoke('bravebot:files:choose-attachments', session) as Promise<FileAttachment[]>
  },
  searchFiles(session: string, query: string, hidden: boolean, folder?: string): Promise<FileSearch> {
    return ipcRenderer.invoke('bravebot:files:search', session, query, hidden, folder) as Promise<FileSearch>
  },

  /**
   * Hand a file to whichever app the system assigns its type.
   *
   * The same pair, checked the same way, and only ever a regular file inside the session's own
   * folder. Never throws; a refusal comes back in `status`, because somebody double-clicked and
   * deserves to hear that nothing happened.
   */
  openFile(session: string, path: string, folder?: string): Promise<OpenOutcome> {
    return ipcRenderer.invoke('bravebot:files:open', session, path, folder) as Promise<OpenOutcome>
  },

  /** A native picker grants this app run access to a configuration override. */
  selectSettings(clear = false): Promise<import('../shared/agent-settings').AgentSettings | null> {
    return ipcRenderer.invoke('bravebot:settings:select', clear)
  },
  /**
   * Change the running agent's diagnostic log level until the app quits (DIAG-11). Rejects a word
   * that is not a level, and when the agent does not answer.
   */
  setLogLevel(level: import('../shared/protocol').LogLevel): Promise<import('../shared/protocol').DiagnosticLogSet> {
    return ipcRenderer.invoke('bravebot:diagnostic-log:set-level', level)
  },
  /** Writes the file; reading it back is `hooks.inspect`, which the agent answers. */
  saveHooks(text: string, expected: string | null): Promise<void> { return ipcRenderer.invoke('bravebot:hooks:save', text, expected) },
  /** Ask the user for a project directory, natively. */
  chooseDirectory(): Promise<string | null> {
    return ipcRenderer.invoke('bravebot:choose-directory') as Promise<string | null>
  },

  /**
   * Write the conversation to a file the user picks.
   *
   * The structured turns cross, not a finished document. The main process serializes them
   * and writes the result, so what lands on disk is something it composed from a value it
   * parsed rather than bytes this side handed over — the same discipline `writeLayout`
   * follows, for a value that matters rather more.
   *
   * There is no read half and no path argument: where the file goes is decided in a native
   * sheet, so the renderer cannot name a destination any more than it can name a project
   * directory. Never throws; a refusal comes back in `status`.
   */
  exportSession(request: ExportRequest): Promise<ExportOutcome> {
    return ipcRenderer.invoke('bravebot:export', request) as Promise<ExportOutcome>
  },

  /**
   * The bug report's text, as the bridge composed it, and the newest log's path (DIAG-9).
   *
   * None of the four below takes text, a URL or a path. A save asks for the report again and
   * writes that, a page is one of two names, and the log shown is the one the bridge names.
   */
  composeBugReport(): Promise<Composed> {
    return ipcRenderer.invoke('bravebot:bug-report:compose') as Promise<Composed>
  },
  /** Save the report where the person chooses in a native sheet, readable by them alone. */
  saveBugReport(): Promise<SaveOutcome> {
    return ipcRenderer.invoke('bravebot:bug-report:save') as Promise<SaveOutcome>
  },
  /** Show the newest diagnostic log in the file manager. False where there is none. */
  showBugReportLog(): Promise<boolean> {
    return ipcRenderer.invoke('bravebot:bug-report:show-log') as Promise<boolean>
  },
  /** Open the releases page or a new issue in the browser (UPDATE-12, DIAG-9). */
  openPage(name: PageName): Promise<boolean> {
    return ipcRenderer.invoke('bravebot:open-page', name) as Promise<boolean>
  },

  /**
   * Listen for menu items being chosen. Returns an unsubscribe.
   *
   * One channel carrying one id, not a general "run this in the renderer" hook. The id is
   * typed as `CommandId | ContextCommandId` where main sends it (`menu.ts` `choose`), and neither
   * union contains a command that answers a question the agent asked; those are answered in the
   * transcript, beside the evidence, and a menu is not beside anything.
   */
  onCommand(
    listener: (id: CommandId | ContextCommandId, context: ContextRef | null) => void,
  ): () => void {
    const handler = (
      _event: IpcRendererEvent,
      id: CommandId | ContextCommandId,
      context: ContextRef | null,
    ) => listener(id, context)
    ipcRenderer.on('bravebot:command', handler)
    // A command chosen with no window builds one, and the main process holds it until this runs.
    ipcRenderer.send('bravebot:commands:ready')
    return () => ipcRenderer.off('bravebot:command', handler)
  },

  /**
   * Ask for the menu that belongs to a thing on screen.
   *
   * Carries which kind of thing and which one, and nothing else. What the menu says is
   * decided in the main process from labels compiled into it — the renderer cannot put a
   * word on screen this way, which is the point: a transcript can hold content the agent
   * read off disk.
   */
  popupContext(reference: ContextRef): void {
    ipcRenderer.send('bravebot:menu:popup', reference)
  },

  /**
   * Tell the menu what is currently possible.
   *
   * Without it "Cancel Turn" is black with nothing running and "Send" is black with an
   * empty composer — a menu offering what the window will refuse. Best-effort and
   * unanswered, like `writeLayout`: a menu item left momentarily wrong is not worth a
   * round trip.
   */
  publishState(state: WindowState): void {
    ipcRenderer.send('bravebot:menu:state', state)
  },

  /**
   * Tell the main process which sessions have lines waiting in the queue.
   *
   * The loop clock in the main process holds a due tick back in those sessions, so a tick never
   * goes ahead of what the person queued (LOOP-6). Unanswered, like `publishState`.
   */
  publishQueued(sessions: string[]): void {
    ipcRenderer.send('bravebot:loops:held', sessions)
  },

  /**
   * Listen for turns the main process sent on a bot's behalf, rather than a person.
   *
   * Two announcements over one channel pair: `consolidating` when such a turn goes out, and
   * `consolidated` when it ends however it ends. The window needs both — the first because a
   * transcript that drew a reply with no prompt above it would be a transcript with a hole in it,
   * and the second because such a turn carries the briefing, so by the time it is over the session
   * is grounded again and the next thing the user types must not carry it a second time.
   *
   * It carries a handle and a slug and no more. Nothing about what was said crosses here; the
   * words arrive as ordinary events like everything else.
   */
  onBotConsolidation(
    listener: (state: {
      session: string
      slug: string | null
      running: boolean
      delivered: boolean
    }) => void,
  ): () => void {
    const started = (_event: IpcRendererEvent, at: { session: string; slug: string }) =>
      listener({ ...at, running: true, delivered: false })
    const ended = (
      _event: IpcRendererEvent,
      at: { session: string; slug: string | null; delivered: boolean },
    ) => listener({ ...at, running: false })
    ipcRenderer.on('bravebot:bots:consolidating', started)
    ipcRenderer.on('bravebot:bots:consolidated', ended)
    return () => {
      ipcRenderer.off('bravebot:bots:consolidating', started)
      ipcRenderer.off('bravebot:bots:consolidated', ended)
    }
  },

  /**
   * Listen for files dropped on a session's conversation. Returns an unsubscribe.
   *
   * Each outcome is a grant id and a name, a path to write as text for a type nothing takes, or a
   * file that was left out. A turn names the grants it carries as `drops`.
   */
  onDrop(listener: (drop: Drop) => void): () => void {
    dropListeners.add(listener)
    return () => dropListeners.delete(listener)
  },

  /**
   * Listen for pictures pasted into a session's composer. Returns an unsubscribe.
   *
   * Each is a grant id and a drawing of the picture, or a picture too large to carry. A turn names
   * the grants it carries as `pastes`.
   */
  onPaste(listener: (paste: Paste) => void): () => void {
    pasteListeners.add(listener)
    return () => pasteListeners.delete(listener)
  },

  /** Listen for the window gaining and losing focus. Returns an unsubscribe. */
  onWindowActive(listener: (active: boolean) => void): () => void {
    const handler = (_event: IpcRendererEvent, active: boolean) => listener(active === true)
    ipcRenderer.on('bravebot:window:active', handler)
    return () => ipcRenderer.off('bravebot:window:active', handler)
  },

  /**
   * Ask to sign in to the ChatGPT or the xAI account, or to the AWS account a Bedrock row names by
   * its `id` (CHATGPT-15, XAI-20, BACKEND-70).
   *
   * Only an ask: the main process decides whether to answer it with a dialog of its own, and only
   * a yes there starts the sign-in. `null` is an ask that was dropped or answered no. Nothing here
   * says whether a sign-in is stored; the main process learns that from the bridge.
   */
  signIn(way: SignInWay, id: string | null = null, session?: string): Promise<SignInAnswer> {
    return ipcRenderer.invoke('bravebot:signIn', way, id, session) as Promise<SignInAnswer>
  },
  /** The sign-in running, for a page that reloaded while it waits. */
  signInCurrent(): Promise<SignInCurrent | null> {
    return ipcRenderer.invoke('bravebot:signIn:current') as Promise<SignInCurrent | null>
  },
  cancelSignIn(attempt: Attempt): Promise<void> {
    return ipcRenderer.invoke('bravebot:signIn:cancel', attempt) as Promise<void>
  },
  /** Bring back the window that shows the sign-in's URL or code. */
  showSignInWindow(): Promise<boolean> {
    return ipcRenderer.invoke('bravebot:signIn:show') as Promise<boolean>
  },
  /**
   * Listen for a sign-in starting to wait and ending. Returns an unsubscribe. The URL, the address
   * and the code are not in what crosses (CHATGPT-16, XAI-21).
   */
  onSignIn(listener: (notice: SignInNotice) => void): () => void {
    const handler = (_event: IpcRendererEvent, notice: SignInNotice) => listener(notice)
    ipcRenderer.on('bravebot:signIn:event', handler)
    return () => ipcRenderer.off('bravebot:signIn:event', handler)
  },

  /**
   * Ask to enter the Brave Premium key or a gateway's key (PREM-16, CRED-24).
   *
   * Only an ask: the main process checks with the bridge that a key can be kept and opens a key
   * window of its own, where the key is typed. The key never comes to this page. `null` is an ask
   * that was dropped.
   */
  enterKey(way: KeyWay, id: string | null, session?: string): Promise<KeyAnswer> {
    return ipcRenderer.invoke('bravebot:enterKey', way, id, session) as Promise<KeyAnswer>
  },
  /** The key window open, for a page that reloaded meanwhile. */
  enterKeyCurrent(): Promise<{ way: KeyWay; id: string | null } | null> {
    return ipcRenderer.invoke('bravebot:enterKey:current') as Promise<{ way: KeyWay; id: string | null } | null>
  },
  /** Bring back the key window. */
  showKeyWindow(): Promise<boolean> {
    return ipcRenderer.invoke('bravebot:enterKey:show') as Promise<boolean>
  },
  /** Listen for the key window opening and ending. Returns an unsubscribe. The key is not in what crosses. */
  onKeyEntry(listener: (notice: KeyNotice) => void): () => void {
    const handler = (_event: IpcRendererEvent, notice: KeyNotice) => listener(notice)
    ipcRenderer.on('bravebot:enterKey:event', handler)
    return () => ipcRenderer.off('bravebot:enterKey:event', handler)
  },

  /** Listen for everything the agent announces. Returns an unsubscribe. */
  onEvent(listener: (event: BridgeEvent) => void): () => void {
    const handler = (_event: IpcRendererEvent, message: BridgeEvent) => listener(message)
    ipcRenderer.on('bravebot:event', handler)
    return () => ipcRenderer.off('bravebot:event', handler)
  },
}

contextBridge.exposeInMainWorld('bravebot', api)

export type BravebotApi = typeof api
