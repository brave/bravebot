import { droppedPaths, withDrops } from './drops'
import { attachmentPaths } from './files'
import { withPastes } from './pastes'

/**
 * What the request handler forwards for `model.set`: the model the window picked, and the folder of
 * the session it names, which `rootOf` answers. A recorded pick is outranked by settings naming a
 * model (BACKEND-11), so the bridge ranks it against that folder, and a folder the window states
 * itself never crosses.
 */
export function modelSetParams(params: unknown, rootOf: (session: string) => string | undefined): Record<string, unknown> {
  const session = (params as { session?: unknown } | null)?.session
  return { ...sanitised('model.set', params), directory: rootOf(typeof session === 'string' ? session : '') }
}

/**
 * The params a method is allowed to have arrived with.
 *
 * `turn.send` takes three lists of file paths, and all of them are admitted to the planner as
 * *trusted* input: `files`, read inside the workspace; `dropped`, read as text anywhere on the
 * disk; and `attachments`, pictures and PDFs read as bytes anywhere on the disk. It also takes
 * `images`, pasted pictures sent as bytes on the footing of the prompt. Nothing else the renderer
 * can say has that reach: the file tree is confined to roots this process learnt from the agent,
 * the folder picker is native, and the preload has never carried a file's contents in either
 * direction. A window that could name any of these would be a window that could read any file on
 * the machine, or put any bytes in front of the planner as the person's own, which is a larger
 * change than any feature is worth.
 *
 * So they are removed here rather than trusted here, and `files` is composed again from the
 * tokens the native picker left. The bridge adds the names the prompt gives with `@`, read out of
 * the prompt and confined to the session's workspace by the read the turn makes (NAME-9). A window
 * can name a project file by writing it into the prompt, as a person typing `@` in the terminal
 * does, and it cannot name anything outside the workspace or put a path into any list directly.
 * A bot's turn needs `files` and `dropped`, and gets them from `bravebot:bots:send`, which
 * composes the paths itself from a definition this process holds and never from anything that
 * crossed the bridge from a window.
 *
 * The window's own `attachments` is a different list from the agent's: ids of project files the
 * person chose in a native picker, which this process resolves to `files`. It is never forwarded
 * under its own name, so an id list cannot become a list of paths the agent reads as bytes.
 *
 * `drops` is the window's list of files a person dropped, again as ids: grants `drops.ts` minted
 * from paths the preload took off a trusted drop event, which the page never saw. This process
 * turns them into the agent's `dropped` and `attachments` after everything the window said under
 * those names is gone, so the only paths in either are ones a drop put there.
 *
 * A `manifest.run` gets the same composition for the pictures and PDFs dropped on a `/manifest`
 * line: its `attachments` come only from `drops`, and its `files` only names text files by marker
 * and name. It takes no pasted picture, so its `pastes` are not forwarded.
 *
 * `pastes` is the window's list of pictures a person pasted, as ids `pastes.ts` minted for bytes
 * this process read off the clipboard itself. They become the agent's `images` the same way, after
 * whatever the window sent as `images` is gone, so the only bytes there are ones a paste put there.
 *
 * Stripped silently. There is no legitimate caller to warn, and a message saying which key was
 * removed would be a message telling a compromised renderer what to try next.
 */
/**
 * The sessions a window says have lines waiting in its queue, which the loop clock holds back
 * (LOOP-6). Read from the window and only ever used to send fewer ticks: a window that named
 * every session could stop its own loops ticking and do nothing else. Anything but a list of
 * strings is no list, and a list is cut to a size no window has open.
 */
export function heldSessions(value: unknown): string[] | null {
  if (!Array.isArray(value)) return null
  if (!value.every((entry: unknown) => typeof entry === 'string')) return null
  return value.slice(0, 256) as string[]
}

export function sanitised(method: string, params: unknown): Record<string, unknown> {
  const held = (params ?? {}) as Record<string, unknown>
  // A manifest run carries the pictures and PDFs dropped on its `/manifest` line (DROP-4), named by
  // the ids this process minted and composed here into `attachments`, after whatever the window
  // sent as `attachments`, `dropped`, `images` or `pastes` is gone. A granted text file is composed
  // into `dropped`, which the bridge refuses, because a text file on the line goes as its name:
  // `files` is only marker and name pairs the bridge puts back into the task as words. A project
  // path the window puts in `files` is not forwarded (MANIFEST-9), and a name written with `@`
  // stays a word of the task, as it does for `/manifest` in the terminal.
  if (method === 'manifest.run') {
    const files = Array.isArray(held.files)
      ? held.files
          .filter((file: unknown) => typeof file === 'object' && file !== null)
          .map((file: { marker?: unknown; name?: unknown }) => ({ marker: file.marker, name: file.name }))
      : undefined
    const session = typeof held.session === 'string' ? held.session : ''
    const forwarded: Record<string, unknown> = { session: held.session, task: held.task, model: held.model }
    if (files) forwarded.files = files
    // Words of the task, one for each of `drops`, which the bridge titles the run by. Never a path.
    if (Array.isArray(held.markers)) forwarded.markers = held.markers.filter((marker: unknown) => typeof marker === 'string')
    return withDrops(session, held.drops, forwarded)
  }
  // A list is the one thing the window asks for that the agent answers with directories, and the
  // main process offers those as folders a session may be opened in (TRUST-20). A `directory`
  // here would let the window choose which store is read, so the list is always the whole one.
  // The renderer never sends one.
  // The sign-ins are listed for a session and one is forgotten by its way and id, and nothing
  // else crosses, so no field a window adds reaches the bridge as a request to sign in.
  // A level is the only thing a pick records, so no other field reaches the bridge.
  if (method === 'effort.set') return { level: held.level }
  // A model's name is the only thing a pick records. The folder whose settings rank it is added in
  // the main process from the session the window names, so a folder the window states never crosses.
  if (method === 'model.set') return { model: held.model }
  if (method === 'usage_ping.set') return { enabled: held.enabled }
  // The choice is the only thing the switch records, so no other field reaches the bridge.
  if (method === 'crash_reports.set') return { enabled: held.enabled }
  if (method === 'accounts.list') return { session: held.session }
  // Whether to ask which of the accounts' models a conversation uses is read for a session and the
  // model the window picked for it, and nothing else crosses.
  if (method === 'models.startOn') return { session: held.session, model: held.model }
  if (method === 'accounts.signOut') return { session: held.session, way: held.way, id: held.id }
  // A spend report reads a folder and a number of days (CLI-37), and no other field crosses.
  if (method === 'session.stats') return { directory: held.directory, days: held.days }
  if (method === 'session.list') {
    const { directory: _directory, ...rest } = held
    return rest
  }
  // A folder beside the project is opened by the main process's own picker and nothing else
  // (TRUST-9), so a new session carries none the window named. The renderer never sends one.
  if (method === 'session.new') {
    const { directories: _directories, ...rest } = held
    return rest
  }
  // A chat's agent is read for a session and picked by name (ADDRESS-3), and nothing else crosses.
  // Without `name` the bridge only reads, and a `null` one drops the pick, so a name the window did
  // not send is left out.
  if (method === 'session.agent') {
    return held.name === undefined ? { session: held.session } : { session: held.session, name: held.name }
  }
  // The folders are listed for a session and one is closed by the name the agent listed it under.
  if (method === 'session.folders.list') return { session: held.session }
  // A session's loops are listed by its handle, and nothing else crosses.
  if (method === 'loops.list') return { session: held.session }
  if (method === 'session.folders.close') return { session: held.session, path: held.path }
  // Words typed into a turn that is running. The turn is already running with the reach it began
  // with, so a line carries no file under any key. What is forwarded is the line and the names
  // and markers the bridge puts into words (DROP-8): a name is only text, never a path it opens.
  if (method === 'turn.interject') {
    const files = Array.isArray(held.files)
      ? held.files.map((file: { marker?: unknown; name?: unknown }) => ({ marker: file?.marker, name: file?.name }))
      : undefined
    return { session: held.session, target: held.target, prompt: held.prompt, files, pictures: held.pictures }
  }
  // A `/schedule` line is carried out by the driver, which has no request for a file to travel
  // in. What is forwarded is the argument and the names and markers the bridge puts into words
  // (DROP-4): a name is only text, never a path it opens, and no drop or paste grant crosses.
  // A `/loop` line is the same: the driver keeps the line and sends it as each tick's prompt, so a
  // file on it goes as its name and a picture as the sentence that it cannot join (DROP-4). A
  // `/after` line is kept and sent once in the same way (LOOP-18).
  if (method === 'schedule.command' || method === 'loop.command' || method === 'after.command') {
    const files = Array.isArray(held.files)
      ? held.files.map((file: { marker?: unknown; name?: unknown }) => ({ marker: file?.marker, name: file?.name }))
      : undefined
    return { session: held.session, argument: held.argument, files, pictures: held.pictures }
  }
  // A `/watch` line is carried out by the driver too, but a file dropped on it is the file to
  // watch, which its basename does not say. The window names the grant behind each marker and the
  // path is filled in here from the grant (FSWATCH-13), so a name the window sent is not forwarded.
  if (method === 'watch.command') {
    const session = typeof held.session === 'string' ? held.session : ''
    return { session: held.session, argument: held.argument, files: droppedPaths(session, held.drops), pictures: held.pictures }
  }
  // Structured schedule management from the Settings > Schedules page: only the entry id crosses.
  if (method === 'schedule.list') return {}
  if (
    method === 'schedule.pause'
    || method === 'schedule.resume'
    || method === 'schedule.clear'
    || method === 'schedule.run'
  ) {
    return { id: held.id }
  }
  // A `/btw` question carries what was staged on its line (CMD-5) the way a turn does: pictures
  // pasted and pictures or PDFs dropped, named by the ids this process minted and composed here,
  // after whatever the window sent as `images`, `attachments` or `dropped` is gone. A text file on
  // the line is its name (DROP-4), so `files` is only marker and name pairs the bridge puts back
  // into the question as words.
  if (method === 'session.btw') {
    const files = Array.isArray(held.files)
      ? held.files.map((file: { marker?: unknown; name?: unknown }) => ({ marker: file?.marker, name: file?.name }))
      : undefined
    const session = typeof held.session === 'string' ? held.session : ''
    return withPastes(session, held.pastes, withDrops(session, held.drops, { session: held.session, question: held.question, model: held.model, files }))
  }
  if (method !== 'turn.send') return held
  // `recall` and `definition` join the lists for a smaller reason than theirs. `recall` decides
  // whether a prompt is one a person can find again, and `definition` decides which definition a
  // turn is addressed to (MEMORY-10). Both are claims about who asked and what the turn is for,
  // which this process makes from a bot's row and a window does not get to. A window that could
  // name a definition could address a turn to any definition on the machine. `address` is the
  // same claim for one turn (MEMORY-14), made from the bot a person summoned, and goes for the
  // same reason. A definition picked from the `@` list (ADDRESS-3) does not come through here
  // either: the window sends it on `bravebot:definitions:address`, where this process checks it
  // against the definitions the agent resolves before it sets `address`.
  const {
    files: _files,
    dropped: _dropped,
    images: _images,
    recall: _recall,
    definition: _definition,
    address: _address,
    attachments,
    drops,
    pastes,
    ...rest
  } = held
  const session = typeof rest.session === 'string' ? rest.session : ''
  return withPastes(session, pastes, withDrops(session, drops, { ...rest, files: attachmentPaths(session, attachments) }))
}
