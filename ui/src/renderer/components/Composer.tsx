import { memo, useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react'
import type { FileAttachment } from '../../shared/files'
import { projectLabel } from '../../shared/recents'
import { definitionOf, markerPick, offerOf, referencePick, takenIfCurrent, type MentionEntry, type MentionOffer, type MentionPick, type Taken } from '../../shared/mentions'
import { useContextWindow } from '../context-window'
import { earlierMarker, markerAt, summonedMarker, type AddressedDefinition, type Staged, type SummonedBot } from '../staging'
import type { Enhancement } from '../enhancing'
import type { Handoff } from '../handoff'
import type { Queued } from '../live'
import { Button, ButtonMenu, Icon, ProgressRing, TextArea } from '../nala'
import { FileGlyph } from './FileGlyph'
import { AgentPicker } from './AgentPicker'
import { DroppedChip } from './DroppedChip'
import type { DroppedOnTask } from '../transcript'
import { IconButton } from './IconButton'
import { MentionList } from './MentionList'
import { ModelPicker } from './ModelPicker'
import { useAccountModelState } from '../account-model-offer'
import { t } from '../i18n'
import { SessionControlsMenu } from './SessionControlsMenu'
import { SpendLimit } from './SpendLimit'
import { VariantPicker } from './VariantPicker'
import { typing } from '../avatar/clock'
import type { PermissionMode, SandboxMode } from '../../shared/protocol'

/**
 * The bridge's offer for `line`, the draft up to the caret, or nothing offered when it cannot answer
 * or answers out of shape. The last word of that text is the one offered for, so a name written in
 * front of text already in the box is offered as it is at the end of one. It lists the definitions
 * this session resolves ahead of the files (ADDRESS-2).
 */
async function askOffer(session: string, line: string, cursor: number): Promise<MentionOffer> {
  const { ok } = await window.bravebot.request<Partial<MentionOffer>>('mentions.offer', { session, line, cursor, definitions: true })
  return offerOf(ok)
}

/**
 * A line waiting for the turn to end, as typed. `plan` marks a `/manifest` line, which starts a
 * plan run, and `command` marks any line that starts something other than a turn. `dropped` holds
 * the files dropped on the line, which wait with it.
 */
export interface QueuedRow {
  text: string
  plan?: boolean
  command?: boolean
  dropped?: DroppedOnTask[]
}

/** How a waiting message is drawn in the queue: the line as typed, what it starts, and what was dropped on it. */
export const queuedRow = (message: Queued): QueuedRow => {
  const dropped = message.staged.flatMap((item) => item.via === 'drop' ? [{ marker: item.marker, file: item.file }] : [])
  return {
    text: message.prompt,
    plan: message.manifest !== undefined,
    command: message.manifest !== undefined || message.schedule !== undefined || message.aside !== undefined || message.watch !== undefined || message.loop !== undefined,
    ...(dropped.length > 0 ? { dropped } : {}),
  }
}

/** The queue's caption. A command starts something other than a turn, so it is not called one. */
export const queueNote = (rows: QueuedRow[], paused: boolean): string =>
  paused
    ? 'Held until you resume'
    : rows.some((row) => row.command) ? 'Each starts after this one' : 'Each starts a turn of its own after this one'

/** How many lines the field grows to before it starts to scroll. */
const FIELD_MAX_ROWS = 6

/** How many bots the `@` list shows above the files. */
const BOTS_OFFERED = 5

const NO_BOTS: SummonedBot[] = []

/** The bots whose name or slug holds what follows the `@`, in the order they were given. */
function botsFor(bots: SummonedBot[], typed: string | null): SummonedBot[] {
  if (typed === null || bots.length === 0) return NO_BOTS
  const query = typed.toLowerCase()
  return bots.filter((bot) => bot.name.toLowerCase().includes(query) || bot.slug.includes(query)).slice(0, BOTS_OFFERED)
}

export interface ComposerProps {
  /** The field, for the transcript to focus: ⌘L, a sent message, an answered card. */
  input: RefObject<HTMLElement | null>
  session: string
  model: string | null
  running: boolean
  /**
   * A question asked before the first turn is open (trust, the rules a checkout proposes, or a
   * directory it names), and nothing may be sent until it is answered.
   */
  askingTrust: boolean
  /** Why, in words, while one is: said above the box so a person is not left wondering why Send does nothing. */
  waiting?: string | null
  compacting: boolean
  contextTokens?: number
  archived?: number
  /** A card is waiting on the reader, which the placeholder says. */
  pending: boolean
  /** The message is being sent and a conversation made for it, so it cannot be sent again yet. */
  starting?: boolean
  scope: 'bot' | 'conversation'
  /** A bot's chat, an archived bot's included. It runs under the bot's own agent, so none is picked. */
  botChat: boolean
  /** Say why a picked agent was refused. */
  onAgentRefused: (reason: string) => void
  draft: string
  onDraft: (draft: string) => void
  onSend: () => void
  /** Enter while a turn runs: send the line into it, for the planner to read at its next round (INPUT-10). */
  onInterject: () => void
  /** Alt-Enter while a turn runs: hold the line for after it, as a turn of its own. */
  onQueue: () => void
  onCancel: () => void
  onModel: (model: string, scope: 'every' | 'conversation') => void
  /** Absent where no session exists to hold a mode, as on a bot's first page. */
  permissionMode?: PermissionMode
  onMode?: (mode: PermissionMode) => void
  bypassReachable?: boolean
  sandboxMode?: SandboxMode
  onSandbox?: (mode: SandboxMode) => void
  attachments: FileAttachment[]
  onAttach: () => void
  onRemoveAttachment: (id: string) => void
  /** What a drop or a paste staged that the draft still names. */
  staged: Staged[]
  /** Take a staged file or picture off, by taking its marker out of the draft. */
  onRemoveStaged: (marker: string) => void
  /** A text paste: fold it behind a marker where it is long. False where the browser should insert it. */
  onPasteText?: (text: string) => boolean
  /** The bots the `@` list offers to answer a message, which never includes this chat's own (MEMORY-14). */
  summonable?: SummonedBot[]
  /** Stage a bot picked from the list, which `mentions.take` has written into the draft as `taken`. */
  onSummon?: (bot: SummonedBot, taken: Taken) => void
  /** Stage a definition picked from the list, which `mentions.take` has written into the draft as `taken` (ADDRESS-2). */
  onAddress?: (definition: AddressedDefinition, taken: Taken) => void
  onPreview: (path: string) => void
  /** Open a folded paste whole, read-only, by its marker. Changes nothing in the draft (PASTE-13). */
  onPeek: (marker: string) => void
  /** The rewrite of the box that is out or standing in it, and what the person was last told of it (INPUT-50). */
  enhancement?: Enhancement
  /** Ask for the box to be made more specific, which puts the rewrite in the box and sends nothing. */
  onEnhance: () => void
  onStopEnhance: () => void
  /** Escape over a rewrite: put back what was written. Says whether there was a rewrite to put back. */
  onRestoreEnhanced: () => boolean
  onDismissEnhancement: () => void
  /** A Hand Off to New Chat… request that is out, or a brief in the box that Send starts a new chat from (SESSION-34). */
  handoff?: Handoff | null
  onStopHandoff: () => void
  /** Escape over an armed brief: drop it and put back what the box held. Says whether there was one. */
  onEscapeHandoff: () => boolean
  /** Drop the armed brief where the box is empty, or always where `force` is set. */
  onDropHandoff: (force?: boolean) => void
  /** Lines sent into the running turn that it has not read yet. */
  interjected: string[]
  /** Each waiting line, and the files dropped on it that go with it. */
  queued: QueuedRow[]
  queuePaused: boolean
  onResumeQueued: () => void
  onRemoveQueued: (index: number) => void
  /** Why the last message did not go, said on the box it was sent from. */
  refusal: string | null
  onDismissRefusal: () => void
  backendReady: boolean | null
  onSetup: () => void
  onCheckBackend: () => void
  onDiagnostics: () => void
  /** A one-time note docked on top of the box, such as the usage ping notice. Memoised by the caller. */
  notice?: React.ReactNode
  /** The row saying the session's loops are live (LOOP-13), docked on top of the box. Memoised by the caller. */
  loops?: React.ReactNode
  /** Whether files can be attached. A bot view has no session yet, so nothing to attach them to. */
  canAttach?: boolean
  /** The strip under the box: which project this chat runs in, and its branch. */
  footer?: ComposerFooterProps
}

/** Chosen from the project menu: a folder, no project, or the picker. */
export type ProjectChoice = { kind: 'folder'; directory: string } | { kind: 'none' } | { kind: 'pick' }

export interface ComposerFooterProps {
  /** The folder the chat runs in, or `null` for a bot's conversation with no project. */
  directory: string | null
  branch: string | null
  /**
   * What the project menu offers, or `null` once the conversation has started and the project is
   * fixed. `noProject` is offered to a bot only.
   */
  choices: { folders: string[]; noProject: boolean } | null
  onChoose: (choice: ProjectChoice) => void
}

/**
 * The message box, and what is docked to it: the backend notice and the queue above, the
 * attachments inside, the model and the context meter along its foot.
 *
 * Memoised, and given only stable callbacks, so a keystroke re-draws this and not the transcript
 * above it. The draft itself stays with `App`, which saves it per conversation and greys the Send
 * menu item on it.
 */
export const Composer = memo(function Composer(props: ComposerProps): React.JSX.Element {
  const {
    input, session, model, running, askingTrust, compacting, contextTokens, archived, pending, scope, botChat, onAgentRefused,
    draft, onDraft, onCancel, onModel, permissionMode, onMode, bypassReachable, sandboxMode, onSandbox, attachments, onAttach, onRemoveAttachment, staged, onRemoveStaged, onPreview, onPeek,
    interjected, queued, queuePaused, onResumeQueued, onRemoveQueued, refusal, onDismissRefusal, backendReady, onSetup, onCheckBackend, onDiagnostics,
    canAttach = true, footer, notice, loops, starting = false, summonable = NO_BOTS,
    enhancement, onEnhance, onStopEnhance, onDismissEnhancement,
    handoff, onStopHandoff, onDropHandoff,
  } = props
  const accountModel = useAccountModelState()
  // Read by the key handler, which Leo may keep from the first render.
  const latest = useRef(props)
  latest.current = props

  // Leo's TextArea only works out its rows while somebody types, so a restored draft would sit
  // in a one-line box and scroll. Size the field Leo draws from its content instead, and move
  // between heights rather than jumping: measured at `auto` with the transition off, then set
  // back to where it was so the change to the new height is one the browser can animate.
  //
  // Measuring at `auto` and setting the height back is three layouts of the whole window, and
  // the transcript is in it: on a long one that is most of a frame per key. So the height is only
  // measured that way when it might have to shrink; while the text grows, or stays, the field's
  // own scroll height says all there is to say.
  const drafted = useRef(0)
  useLayoutEffect(() => {
    let frame = 0
    let tries = 0
    const fit = () => {
      const field = input.current?.shadowRoot?.querySelector('textarea')
      if (!field) { if (tries++ < 20) frame = requestAnimationFrame(fit); return }
      // Leo starts the field at three rows and only changes that while somebody types, so an empty
      // box would measure three lines tall. One row makes the measurement below the content's own.
      if (field.rows !== 1) field.rows = 1
      const lineHeight = parseFloat(getComputedStyle(field).lineHeight)
      const fieldMax = Number.isFinite(lineHeight) ? lineHeight * FIELD_MAX_ROWS : field.scrollHeight
      const shorter = draft.length < drafted.current
      drafted.current = draft.length
      if (!shorter && field.scrollHeight <= field.clientHeight && field.style.height) return
      const from = field.offsetHeight
      let to = Math.min(fieldMax, field.scrollHeight)
      if (shorter || !field.style.height) {
        field.style.transition = 'none'
        field.style.height = 'auto'
        to = Math.min(fieldMax, field.scrollHeight)
        field.style.height = `${from}px`
        void field.offsetHeight
      }
      if (to === from && field.style.height) return
      field.style.transition = 'height var(--motion-fast)'
      field.style.height = `${to}px`
    }
    fit()
    return () => cancelAnimationFrame(frame)
  }, [draft, session, input])

  // A half-typed `@` name and what it could become (NAME-4). The bridge reads the draft with the
  // terminal's rules and lists the project, and the last answer stays drawn while the next is on
  // its way, so the list does not blink between keys.
  //
  // The name offered for is the last word of the draft up to the caret, so the request follows the
  // caret as well as the text. `caretAt` is where the textarea says the caret is, and `null` before
  // it has said, which is the end of the draft. An answer is kept with the text it was asked for and
  // is used only while the text before the caret is still that text.
  const [offer, setOffer] = useState<{ session: string; line: string; value: MentionOffer } | null>(null)
  const [cursor, setCursor] = useState(0)
  const [dismissed, setDismissed] = useState<string | null>(null)
  const [caretAt, setCaretAt] = useState<number | null>(null)
  const at = Math.min(caretAt ?? draft.length, draft.length)
  const head = draft.slice(0, at)
  // Follows the caret where it moves without the text changing: arrow keys, a click, a selection.
  // The textarea is Leo's, in its shadow root, which may not be drawn yet.
  useEffect(() => {
    let frame = 0
    let tries = 0
    let area: HTMLTextAreaElement | null = null
    const read = () => { if (area) setCaretAt(area.selectionStart) }
    const events = ['keyup', 'click', 'select', 'selectionchange', 'focus']
    const attach = () => {
      area = input.current?.shadowRoot?.querySelector('textarea') ?? null
      if (!area) { if (tries++ < 20) frame = requestAnimationFrame(attach); return }
      for (const name of events) area.addEventListener(name, read)
    }
    attach()
    return () => {
      cancelAnimationFrame(frame)
      if (area) for (const name of events) area.removeEventListener(name, read)
    }
  }, [input, session])
  // Where the caret is once the text is drawn, which the field puts at the end of a draft that was
  // restored or replaced, and after what was typed. A field that does not hold the draft yet has not
  // been given it, so the caret is taken to be at the end.
  useLayoutEffect(() => {
    const area = input.current?.shadowRoot?.querySelector('textarea')
    setCaretAt(area && area.value === draft ? area.selectionStart : null)
  }, [session, draft, input])
  useEffect(() => {
    setCursor(0)
    // A composer with no session yet has no folder to list.
    if (!session) return
    let current = true
    void askOffer(session, head, 0).then((value) => { if (current) setOffer({ session, line: head, value }) })
    return () => { current = false }
  }, [session, head])
  const typed = offer?.session === session ? offer.value.typed : null
  // Escape closes the list for the name being typed, not for every later `@` with the same text.
  useEffect(() => { if (typed === null) setDismissed(null) }, [typed])
  const listing = typed !== null && dismissed !== typed && offer !== null
  const offered = listing ? offer.value.entries : []
  const offeredBots = listing ? botsFor(summonable, typed) : NO_BOTS
  const rows = offeredBots.length + offered.length
  const active = Math.max(0, Math.min(cursor, rows - 1))

  /** The offer for exactly this text before the caret, waiting for it unless the last answer was for it. */
  const freshOffer = async (line: string, row: number): Promise<MentionOffer> =>
    row === 0 && offer?.session === session && offer.line === line ? offer.value : askOffer(session, line, row)
  /** Where the caret is now, which a key or a click may have moved since the last render. */
  const caretNow = (): number => {
    const text = latest.current.draft
    const area = input.current?.shadowRoot?.querySelector('textarea')
    return Math.min(area && area.value === text ? area.selectionStart : text.length, text.length)
  }
  /** The draft up to the caret now, which is the text a list is asked for. */
  const headNow = (): string => latest.current.draft.slice(0, caretNow())
  /** Put the caret at `to` once the draft `text` is in the field, as a drop or a paste does. */
  const placeCaret = (text: string, to: number) => {
    requestAnimationFrame(() => {
      const area = input.current?.shadowRoot?.querySelector('textarea')
      // A key typed before this frame has already put the caret where it belongs.
      if (area?.value !== text) return
      area.setSelectionRange(to, to)
      setCaretAt(to)
    })
  }
  /**
   * Asks the bridge to write `pick` into the draft in place of the word before the caret, and gives
   * what it answered, or `null` where it took nothing. The splice is the bridge's; the draft goes
   * back as it answered and nothing here edits it.
   */
  const take = async (pick: MentionPick): Promise<Taken | null> => {
    const sent = latest.current.draft
    const { ok } = await window.bravebot.request<Taken | null>('mentions.take', { session, draft: sent, caret: caretNow(), pick })
    // The draft changed while the bridge answered, so an answer for the old text is dropped.
    return takenIfCurrent(sent, latest.current.draft, ok)
  }
  /** Whether the text before the caret still ends in the `word` the offer was made for. */
  const endsInWord = (word: string | null): word is string => word !== null && headNow().endsWith(word)
  /**
   * Writes the entry into the draft in place of the word before the caret, and says whether the
   * draft changed. A definition is staged to answer the message instead, and never written as an
   * `@` name (ADDRESS-2).
   */
  const choose = async (entry: MentionEntry, word: string | null): Promise<boolean> => {
    setCursor(0)
    if (!endsInWord(word)) return false
    const definition = definitionOf(entry)
    if (definition) {
      if (!latest.current.onAddress) return false
      const taken = await take(markerPick(definition.marker, earlierMarker(latest.current.staged)))
      if (taken === null) return false
      latest.current.onAddress?.(definition, taken)
      return true
    }
    const taken = await take(referencePick(entry))
    if (taken === null) return false
    latest.current.onDraft(taken.draft)
    placeCaret(taken.draft, taken.caret)
    return true
  }
  /** Stages the bot to answer this message, in place of the half-typed name before the caret. */
  const summon = async (bot: SummonedBot, word: string | null): Promise<boolean> => {
    setCursor(0)
    if (!endsInWord(word) || !latest.current.onSummon) return false
    const taken = await take(markerPick(summonedMarker(bot), earlierMarker(latest.current.staged)))
    if (taken === null) return false
    latest.current.onSummon?.(bot, taken)
    return true
  }
  /**
   * The row `at` of the list for `line`: a bot, or a file with the bridge's answer for its row.
   * Bots come first, so a file's row in the bridge's list is `at` less the bots shown.
   */
  const rowAt = async (line: string, at: number): Promise<{ value: MentionOffer; bot: SummonedBot | null; entry: MentionEntry | undefined }> => {
    const first = await freshOffer(line, 0)
    const bots = botsFor(latest.current.summonable ?? NO_BOTS, first.typed)
    if (at < bots.length) return { value: first, bot: bots[at] ?? null, entry: undefined }
    const fileRow = at - bots.length
    const value = fileRow === 0 ? first : await freshOffer(line, fileRow)
    return { value, bot: null, entry: value.entries[Math.min(fileRow, value.entries.length - 1)] }
  }
  /** Enter: complete a half-typed name, or send a line whose last name is finished (NAME-7). */
  const enter = async (line: string, at: number) => {
    if (session) {
      const { value, bot, entry } = await rowAt(line, at)
      const open = value.typed !== null && dismissed !== value.typed
      if (open && bot && await summon(bot, value.word)) return
      if (open && value.completes && entry && await choose(entry, value.word)) return
    }
    const props = latest.current
    if (props.askingTrust || props.starting || props.backendReady === false || !props.draft.trim()) return
    if (props.running) props.onInterject()
    else submit()
  }

  // Read by the key handler for the reason `latest` is.
  const mention = useRef({ typed, rows, active, dismissed, rowAt, choose, summon, enter, headNow })
  mention.current = { typed, rows, active, dismissed, rowAt, choose, summon, enter, headNow }

  // A box emptied, by sending or by hand, ends a rewrite: what the person wrote is not waiting to
  // come back, and Escape in a later message must not bring it.
  const holdsRewrite = !!enhancement?.rewritten
  useEffect(() => { if (holdsRewrite && !draft.trim()) onDismissEnhancement() }, [holdsRewrite, draft, onDismissEnhancement])
  // A box emptied drops an armed handoff (SESSION-34): the next message is an ordinary one.
  const holdsBrief = !!handoff?.armed
  useEffect(() => { if (holdsBrief && !draft.trim()) onDropHandoff() }, [holdsBrief, draft, onDropHandoff])

  const blocked = askingTrust || backendReady === false || starting
  const canSend = !blocked && draft.trim().length > 0

  const submit = () => { latest.current.onSend() }

  return (
    <footer className="composer" data-paste-session={session}>
      <div className="composer-stack">
        {notice}
        {loops}
        {backendReady === false && <BackendTray onSetup={onSetup} onCheckBackend={onCheckBackend} onDiagnostics={onDiagnostics} />}
        {interjected.length > 0 && (
          <div className="composer-tray interjected-messages" role="group" aria-label="Sent to this turn" data-test="interjected-messages">
            <div className="tray-head">
              <span className="tray-title">Sent to this turn <span className="num">· {interjected.length}</span></span>
              <span className="tray-note">Read at the next round</span>
            </div>
            {interjected.map((text, index) => (
              <div className="tray-row" key={index}>
                <span className="tray-text" data-tooltip={text}>{text}</span>
              </div>
            ))}
          </div>
        )}
        {queued.length > 0 && (
          <div className="composer-tray queued-messages" role="group" aria-label="Queued messages">
            <div className="tray-head">
              <span className="tray-title">{queuePaused ? 'Queue paused' : 'Queued'} <span className="num">· {queued.length}</span></span>
              <span className="tray-note">{queueNote(queued, queuePaused)}</span>
              {queuePaused && (
                <Button kind="plain" size="tiny" className="tray-action" aria-label="Resume queue"
                  isDisabled={running || backendReady === false} onClick={onResumeQueued}>Resume</Button>
              )}
            </div>
            {queued.map(({ text, plan, dropped = [] }, index) => (
              <div className="tray-row" key={index}>
                {plan && <span className="tray-mark plan-task-mark">Plan</span>}
                <span className="tray-line">
                  <span className="tray-text" data-tooltip={text}>{text}</span>
                  {dropped.map((item) => <DroppedChip key={item.marker} marker={item.marker} file={item.file} />)}
                </span>
                <IconButton icon="close" size="tiny" label={`Remove queued message ${index + 1}`} tooltip="Remove"
                  onClick={() => onRemoveQueued(index)} />
              </div>
            ))}
          </div>
        )}
        {enhancement?.asking && (
          <div className="composer-tray composer-notice enhancing" role="status" data-test="enhancing">
            <Icon name="sparkles" />
            <span className="notice-text">Making the message more specific…</span>
            <Button size="tiny" kind="plain" onClick={onStopEnhance}>Stop</Button>
          </div>
        )}
        {!enhancement?.asking && enhancement?.note && (
          <div className="composer-tray composer-notice enhanced" role="status" data-test="enhanced-note">
            <Icon name="sparkles" />
            <span className="notice-text">{enhancement.note}</span>
            {enhancement.rewritten && (
              <Button size="tiny" kind="plain" data-test="enhance-put-back" onClick={() => { props.onRestoreEnhanced() }}>Put back mine</Button>
            )}
            <IconButton icon="close" size="tiny" label="Dismiss" tooltip="Dismiss" onClick={onDismissEnhancement} />
          </div>
        )}
        {handoff?.asking && (
          <div className="composer-tray composer-notice handing-off" role="status" data-test="handing-off">
            <Icon name="message-bubble" />
            <span className="notice-text">Writing a brief for a new chat…</span>
            <Button size="tiny" kind="plain" onClick={onStopHandoff}>Stop</Button>
          </div>
        )}
        {!handoff?.asking && handoff?.armed && (
          <div className="composer-tray composer-notice handoff-armed" role="status" data-test="handoff-armed">
            <Icon name="message-bubble" />
            <span className="notice-text">Sending starts a new chat with this brief. Escape puts back your message.</span>
            <IconButton icon="close" size="tiny" label="Keep the brief in this chat" tooltip="Send in this chat instead" onClick={() => onDropHandoff(true)} />
          </div>
        )}
        {askingTrust && props.waiting && (
          <div className="composer-tray composer-notice question-waiting" role="status" data-test="question-waiting">
            <Icon name="shield-done" />
            <span className="notice-text">{props.waiting}</span>
          </div>
        )}
        {refusal && (
          <div className="composer-tray composer-notice send-refused" role="alert" data-test="send-refused">
            <Icon name="warning-triangle-outline" />
            <span className="notice-text"><strong>Not sent</strong> · {refusal}</span>
            <IconButton icon="close" size="tiny" label="Dismiss" tooltip="Dismiss" onClick={onDismissRefusal} />
          </div>
        )}
        <div className={`composer-shell${footer ? ' with-footer' : ''}`}>
        <div className="composer-box">
          {(attachments.length > 0 || staged.some((item) => item.via !== 'summon' && item.via !== 'address')) && (
            <div className="attachment-chips">
              {attachments.map((file) => (
                <span className="attachment-chip" key={file.id}>
                  <FileGlyph name={file.path} />
                  <button type="button" className="attachment-name" data-tooltip={`Preview ${file.path}`}
                    onClick={() => onPreview(file.path)}>{file.path.split('/').at(-1)}</button>
                  <IconButton icon="close" size="tiny" label={`Remove attachment ${file.path}`} tooltip="Remove"
                    onClick={() => onRemoveAttachment(file.id)} />
                </span>
              ))}
              {staged.map((item) => {
                // A summoned bot or an addressed definition is not a chip: its marker stays in the
                // message and is drawn as the reply's label once the message is sent.
                if (item.via === 'summon' || item.via === 'address') return null
                if (item.via === 'text') {
                  return (
                    <span className="attachment-chip dropped" key={item.marker} data-test="pasted-text-chip">
                      <FileGlyph name="pasted.txt" />
                      {/* The label names the paste once; the marker it stands for in the draft is in
                          the controls' accessible names. */}
                      <button type="button" className="attachment-name words" aria-label={`View ${item.marker}`}
                        data-tooltip="View pasted text" data-tooltip-shortcut="⌥V" aria-keyshortcuts="Alt+V"
                        data-test="pasted-text-peek" onClick={() => onPeek(item.marker)}>{`Pasted text #${item.pasted.number}`}</button>
                      <span className="attachment-meta">{`${item.pasted.lines} ${item.pasted.lines === 1 ? 'line' : 'lines'}`}</span>
                      <IconButton icon="close" size="tiny" label={`Remove ${item.marker} Pasted text`} tooltip="Remove"
                        onClick={() => onRemoveStaged(item.marker)} />
                    </span>
                  )
                }
                const name = item.via === 'drop' ? item.file.name : 'Pasted image'
                const thumbnail = item.via === 'drop' ? item.file.thumbnail : item.picture.thumbnail
                return (
                  <span className="attachment-chip dropped" key={item.marker} data-test={item.via === 'drop' ? 'dropped-chip' : 'pasted-chip'}>
                    {thumbnail
                      ? <img className="attachment-thumb" src={thumbnail} alt="" />
                      : <FileGlyph name={item.via === 'drop' ? item.file.name : 'image.png'} />}
                    <span className={`attachment-label${item.via === 'paste' ? ' words' : ''}`} data-tooltip={name}>{name}</span>
                    <span className="attachment-marker">{item.marker}</span>
                    <IconButton icon="close" size="tiny" label={`Remove ${item.marker} ${name}`} tooltip="Remove"
                      onClick={() => onRemoveStaged(item.marker)} />
                  </span>
                )
              })}
              {(attachments.length > 0 || staged.some((item) => item.via === 'drop' || item.via === 'paste')) && (
                <span className="attachment-trust" tabIndex={0}
                  data-tooltip="Attached files and pasted pictures are sent with your message as trusted context: the model reads them as you wrote them.">
                  <Icon name="warning-triangle-outline" />Sent as trusted context
                </span>
              )}
            </div>
          )}
          <TextArea ref={input} mode="plain" minRows={1} maxRows={FIELD_MAX_ROWS} value={draft} aria-label="Message the agent"
            placeholder={pending ? 'Draft your next message while you review…' : 'Let’s do something great'}
            // The open bot's face watches the field while a person types in it.
            onInput={({ value }) => { onDraft(value); typing() }}
            onPaste={({ innerEvent }) => {
              const event = innerEvent as unknown as ClipboardEvent
              // The preload's capture listener has already taken a picture paste (PASTE-7).
              if (event.defaultPrevented) return
              const text = event.clipboardData?.getData('text/plain') ?? ''
              if (latest.current.onPasteText?.(text)) event.preventDefault()
            }}
            onKeyDown={({ innerEvent }) => {
              const event = innerEvent as unknown as KeyboardEvent
              const now = latest.current
              const composing = event.isComposing || event.keyCode === 229
              const list = mention.current
              const plain = !event.shiftKey && !event.metaKey && !event.ctrlKey && !event.altKey
              if (!composing && plain && list.rows > 0) {
                if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                  event.preventDefault()
                  setCursor(Math.max(0, Math.min(list.rows - 1, list.active + (event.key === 'ArrowDown' ? 1 : -1))))
                  return
                }
                if (event.key === 'Escape') {
                  event.preventDefault()
                  event.stopPropagation()
                  setDismissed(list.typed)
                  return
                }
              }
              if (!composing && plain && event.key === 'Tab' && list.rows > 0) {
                event.preventDefault()
                void list.rowAt(list.headNow(), list.active).then(({ value, bot, entry }) => {
                  if (value.typed === null) return
                  if (bot) void mention.current.summon(bot, value.word)
                  else if (entry) void mention.current.choose(entry, value.word)
                })
                return
              }
              // Alt-V opens a folded paste whole when the caret is on its marker. It is matched on the
              // physical key because Option-V types a character on macOS, and that character still
              // types when the caret is anywhere else.
              if (event.code === 'KeyV' && event.altKey && !event.shiftKey && !event.metaKey && !event.ctrlKey && !composing) {
                const field = event.target as HTMLTextAreaElement | null
                const caret = field?.selectionStart ?? now.draft.length
                const found = markerAt({ made: 0, staged: now.staged }, now.draft, caret)
                if (found) {
                  event.preventDefault()
                  if (!event.repeat) now.onPeek(found.marker)
                  return
                }
              }
              // Make the message more specific (INPUT-50). It only rewrites the box, so it is free to
              // use where Enter is not: it never sends anything.
              if (event.key.toLowerCase() === 'e' && event.shiftKey && (event.metaKey || event.ctrlKey) && !event.altKey && !composing) {
                event.preventDefault()
                if (!event.repeat) now.onEnhance()
                return
              }
              // Escape puts back what was written over a rewrite, or stops a request for one.
              if (event.key === 'Escape' && !composing && !now.running && !openElsewhere()) {
                if (now.enhancement?.asking) {
                  event.preventDefault()
                  now.onStopEnhance()
                  return
                }
                if (now.enhancement?.rewritten && now.onRestoreEnhanced()) {
                  event.preventDefault()
                  return
                }
                // Escape over a brief drops the handoff and puts back what the box held (SESSION-34).
                if (now.handoff?.asking) {
                  event.preventDefault()
                  now.onStopHandoff()
                  return
                }
                if (now.handoff?.armed && now.onEscapeHandoff()) {
                  event.preventDefault()
                  return
                }
              }
              if (event.key === 'Escape' && now.running && !composing && !openElsewhere()) {
                event.preventDefault()
                now.onCancel()
                return
              }
              // Holds the line for after the turn: its own turn, and paused by Stop, where Enter sends
              // it into the turn that is running.
              if (event.key === 'Enter' && event.altKey && !event.shiftKey && !event.metaKey && !event.ctrlKey && !composing) {
                event.preventDefault()
                if (!event.repeat && now.running && now.draft.trim() && !now.askingTrust && !now.starting && now.backendReady !== false) now.onQueue()
                return
              }
              if (event.key === 'Enter' && plain && !composing) {
                event.preventDefault()
                // The round button is Stop for the whole time a reply is generating. Enter still
                // sends a follow-up, into the turn that is running.
                if (!event.repeat) void list.enter(list.headNow(), list.active)
              }
            }} />
          <div className="composer-toolbar">
            <IconButton icon="attachment" label="Attach files" className="attach-files" onClick={onAttach}
              disabled={!canAttach} tooltip={!canAttach ? 'Send a first message, then attach files' : 'Attach files'} />
            <IconButton icon="sparkles" label="Make the message more specific" className="enhance-message"
              data-test="enhance-message" shortcut="⌘⇧E"
              onClick={onEnhance}
              disabled={blocked || running || !!enhancement?.asking || draft.trim().length === 0}
              tooltip="Rewrite the message to be more specific, for you to edit before you send it" />
            <span className="toolbar-spacer" />
            {running && (
              <Button kind="plain" size="tiny" className="queue-for-after" data-test="queue-message"
                isDisabled={blocked || draft.trim().length === 0}
                data-tooltip="Hold this message until the turn ends, then send it as a turn of its own (Alt+Enter)"
                onClick={props.onQueue}>Queue for after</Button>
            )}
            <ContextMeter session={session} model={model} tokens={contextTokens} archived={archived} compacting={compacting} />
            {onMode && <SpendLimit key={`limit-${session}`} session={session} running={running} pending={pending} />}
            <SessionControlsMenu key={`controls-${session}`} permissionMode={permissionMode} onPermissionMode={onMode}
              bypassReachable={bypassReachable} sandboxMode={sandboxMode} onSandboxMode={onSandbox} />
            {!botChat && <AgentPicker key={`agent-${session}`} session={session} askingTrust={askingTrust} running={running} onRefused={onAgentRefused} />}
            <VariantPicker key={`variant-${session}`} session={session} model={model} running={running} />
            <ModelPicker compact session={session} scope={scope} key={session} model={model} disabled={running} onChoose={onModel} />
            {/* The question about the accounts' models, offered rather than opened, so it takes no
                focus until the person presses it (CHATGPT-16, BACKEND-39, UI-003). */}
            {accountModel.offer?.handle === session && !running && (
              <Button kind="outline" size="tiny" className="pick-account-model-open" data-test="pick-account-model-open"
                data-tooltip={t.uiPickAccountModelOpenHint()} onClick={accountModel.offer.open}>
                {t.uiPickAccountModelOpen()}
              </Button>
            )}
            <IconButton icon={running ? 'stop-circle' : 'arrow-up'} label={running ? 'Stop' : 'Send'}
              shortcut={running ? '⌘.' : '⌘↩'}
              kind={running ? 'plain' : 'filled'} size="medium" className={running ? 'send stop' : 'send'}
              onClick={() => { if (running) onCancel(); else submit() }}
              disabled={!running && !canSend}
              data-test={running ? 'stop-turn' : 'send-message'} />
          </div>
        </div>
        {footer && <ComposerFooter {...footer} disabled={running} />}
        </div>
        {rows > 0 && <MentionList bots={offeredBots} entries={offered} active={active} onActive={setCursor}
          onChoose={(entry) => { void choose(entry, offer?.value.word ?? null) }}
          onSummon={(bot) => { void summon(bot, offer?.value.word ?? null) }} />}
      </div>
    </footer>
  )
})

/**
 * The strip under the message box: the project on the left, the branch on the right.
 *
 * The project is a menu until the first message is sent, and plain text after that, because a
 * conversation cannot move to another folder once it has started. The branch is read off the
 * checkout and only shown.
 */
function ComposerFooter({ directory, branch, choices, onChoose, disabled }: ComposerFooterProps & { disabled: boolean }): React.JSX.Element {
  const label = directory === null ? 'No project' : projectLabel(directory)
  return (
    <div className="composer-footer" data-test="composer-footer">
      {choices ? (
        <ProjectMenu directory={directory} choices={choices} onChoose={onChoose} disabled={disabled} variant="footer" />
      ) : (
        <span className="composer-project" data-tooltip={directory ?? 'This bot’s own folder'}>
          <Icon name="folder-open" />{label}
        </span>
      )}
      <span className="toolbar-spacer" />
      {branch && (
        <span className="composer-branch" data-tooltip={`Branch ${branch}`}>
          <Icon name="fork-arrows" /><span className="composer-branch-name">{branch}</span>
        </span>
      )}
    </div>
  )
}

/**
 * The menu of projects a chat can move to before anything is said in it.
 *
 * One menu, opened from two places: the button in the composer's footer, and the project's name in
 * the greeting over a new chat. Both show the same list and make the same choice.
 */
export function ProjectMenu({ directory, choices, onChoose, disabled = false, variant }: {
  directory: string | null
  choices: NonNullable<ComposerFooterProps['choices']>
  onChoose: (choice: ProjectChoice) => void
  disabled?: boolean
  variant: 'footer' | 'title'
}): React.JSX.Element {
  const [open, setOpen] = useState(false)
  const label = directory === null ? 'No project' : projectLabel(directory)
  const choose = (choice: ProjectChoice) => { setOpen(false); onChoose(choice) }
  return (
    <ButtonMenu className={`project-menu recent-menu ${variant}`} isOpen={open} placement={variant === 'title' ? 'bottom' : 'top-start'}
      flip={variant === 'footer'} positionStrategy="fixed" onChange={({ isOpen }) => setOpen(isOpen)}>
      {variant === 'footer' ? (
        <Button slot="anchor-content" kind="plain-faint" size="tiny" className="project-trigger" isDisabled={disabled}
          aria-haspopup="menu" aria-expanded={open} aria-label={`Project: ${label}`} data-tooltip={directory ?? 'This bot’s own folder'}
          data-test="project-trigger">
          <Icon name="folder-open" slot="icon-before" />
          {label}
          <Icon name="carat-down" slot="icon-after" />
        </Button>
      ) : (
        <button type="button" slot="anchor-content" className="fresh-project" disabled={disabled}
          aria-haspopup="menu" aria-expanded={open} aria-label={`Project: ${label}. Choose another`}
          data-tooltip={directory ?? 'This bot’s own folder'} data-test="greeting-project">
          {label}
        </button>
      )}
      {choices.noProject && (
        <leo-menu-item onClick={() => choose({ kind: 'none' })}>
          <span className="menu-icon-row"><Icon name="message-bubble" />No project</span>
        </leo-menu-item>
      )}
      {choices.folders.map((folder) => (
        <leo-menu-item key={folder} onClick={() => choose({ kind: 'folder', directory: folder })}>
          <span className="menu-icon-row">
            <Icon name="folder" />
            <span className="menu-text">
              <span className="menu-title">{projectLabel(folder)}</span>
              <span className="menu-subtitle menu-path">{folder}</span>
            </span>
          </span>
        </leo-menu-item>
      ))}
      <leo-menu-item onClick={() => choose({ kind: 'pick' })} data-test="project-pick">
        <span className="menu-icon-row"><Icon name="folder-open" />Select project…</span>
      </leo-menu-item>
    </ButtonMenu>
  )
}

/**
 * Something else that Escape belongs to: the find bar, or a menu still open. Leo draws a
 * ButtonMenu's list only while it is open, so a list in its shadow root is an open menu.
 */
function openElsewhere(): boolean {
  if (document.querySelector('.find-bar')) return true
  return [...document.querySelectorAll('leo-buttonmenu')].some((menu) => menu.shadowRoot?.querySelector('[role="menu"]'))
}

/** The backend notice, in the tray shape the queue uses, docked on the box it stops. */
export function BackendTray({ onSetup, onCheckBackend, onDiagnostics }: {
  onSetup: () => void
  onCheckBackend: () => void
  onDiagnostics: () => void
}): React.JSX.Element {
  return (
    <div className="composer-tray composer-notice backend-status" role="status">
      <Icon name="warning-triangle-outline" />
      <span className="notice-text"><strong>Backend not set up</strong> · You can browse conversations and prepare drafts.</span>
      <span className="notice-actions">
        <Button size="tiny" kind="plain" onClick={onSetup}>Setup help</Button>
        <Button size="tiny" kind="plain" onClick={onCheckBackend}>Check again</Button>
        <Button size="tiny" kind="plain-faint" onClick={onDiagnostics}>Diagnostics</Button>
      </span>
    </div>
  )
}

/**
 * How full the model's context was at the last request, as a ring.
 *
 * The sentence is kept, in text a screen reader and a driver can find, and in the tooltip: a ring
 * alone says "most of it" and not how much. The fraction is drawn only against a window the
 * catalogue gave; without one the ring is an empty track rather than a guess.
 */
function ContextMeter({ session, model, tokens, archived, compacting }: {
  session: string
  model: string | null
  tokens?: number
  archived?: number
  compacting: boolean
}): React.JSX.Element {
  const size = useContextWindow(session, model, (tokens ?? 0) > 0)
  const said = compacting ? 'Summarising context…'
    : tokens === undefined ? 'Context measurement unavailable'
      : tokens === 0 ? 'Context not yet measured'
        : `${tokens.toLocaleString()} context tokens at last request`
  const fraction = size && tokens ? Math.min(1, tokens / size) : 0
  const share = size && tokens ? `${Math.round(fraction * 100)}% of ${size.toLocaleString()}` : null
  const level = fraction >= 0.95 ? 'full' : fraction >= 0.8 ? 'high' : ''
  const tooltip = [said, share, archived ? 'Earlier context summarised' : null].filter(Boolean).join(' · ')
    + '. The size of the model’s last request, not the tokens used so far.'
  return (
    <span className={`context-meter ${level}`} tabIndex={0} data-tooltip={tooltip} data-test="context-meter">
      <span className="meter-ring" aria-hidden="true">
        <ProgressRing mode={compacting ? 'indeterminate' : 'determinate'} progress={fraction} />
      </span>
      <span className="visually-hidden">
        <span>{said}</span>
        {share && <span> · {share}</span>}
        {!!archived && <span> · Earlier context summarised</span>}
      </span>
    </span>
  )
}
