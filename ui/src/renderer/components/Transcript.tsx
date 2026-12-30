import { Watches } from './Watches'
import { LoopStatus } from './LoopStatus'
import type { Enhancement } from '../enhancing'
import type { Handoff } from '../handoff'
import type { FileAttachment } from '../../shared/files'
import { Permissions } from './Permissions'
import { Memories } from './Memories'
import { createContext, Fragment, memo, useContext, useLayoutEffect, useEffect, useMemo, useRef, useState } from 'react'
import { useEvent } from '../hooks'
import { IconButton } from './IconButton'
import { DroppedChip } from './DroppedChip'
import { IconMenu } from './IconMenu'
import { CopyButton } from './CopyButton'
import { isConfined, type Ambient, type ManifestError, type RunRecord as SavedRun, type PermissionMode, type SandboxMode, type SettingsRules, type AskAnswer, type AskPrompt, type Checking, type Hook, type KeptTrust, type RewindPoint, type Waiting, type Shown, type TodoRow } from '../../shared/protocol'
import * as t from '../transcript'
// `t` is the transcript here, so the window's words go by another name.
import { t as words } from '../i18n'
import * as asking from '../asking'
import { drawCommand } from '../../shared/connectors'
import type { Side } from '../columns'
import type { ExportFormat } from '../../shared/export'
import { Diff } from './Diff'
import { BackendTray, Composer, ProjectMenu, type ComposerFooterProps, type QueuedRow } from './Composer'
import { BotView } from './BotView'
import type { BotConversation } from '../../shared/bot-history'
import type { FolderQuestion, RefusedFolder, RulesQuestion, SessionSummary, SharedSkillsQuestion } from '../../shared/protocol'
import { unopened, waitingOn as firstAsked, waitingWords } from '../project-questions'
import { Toasts } from './Toasts'
import { ForkIcon } from './ForkIcon'
import { ago, contextMenu } from './Sessions'
import { Markdown } from './Markdown'
import { BotAvatar, BotFace, type Doing } from './BotAvatar'
import type { Bot } from '../../shared/bots'
import { projectLabel } from '../../shared/recents'
import { conversationPreferences, setConversation } from '../experience'
import { ErrorCard } from './ErrorCard'
import { RunRecord } from './RunRecord'
import { failureSummary } from '../failure'
import { FailureSentence } from './FailureSentence'
import { FilePreview } from './FilePreview'
import { ThinkingTail } from './ThinkingTail'
import { TurnFooter, TurnNotices, type OpenAudit } from './TurnDetails'
import { LabelChip } from './LabelChip'
import type { Turns, TurnDisclosure } from '../turn-details'
import { Alert, Button, Collapse, Icon, Input, Label, ProgressRing, type IconName } from '../nala'
import { middleTruncate } from '../truncate'
import { reconnectingWords, type RetryDue } from '../retry'
import { pointForPrompt, undoRow } from '../rewind'
import { Answers, Approve, useNote, type NoteOptions } from './Approval'
import { showToast } from '../toasts'
import { EMPTY_STAGING, named, pasteText, stageDefinition, stageDrop, stagePaste, stageSummon, stageText, withoutMarker, type AddressedDefinition, type Staging, type SummonedBot } from '../staging'
import type { Taken } from '../../shared/mentions'
import { placeCards, summonedIn, summonMarker, type Placement, type Summon } from '../../shared/summons'
import type { Drop } from '../../shared/drops'
import { GOAL_COMMANDS, type GoalTone } from '../../shared/goal'
import type { Paste, PastedText } from '../../shared/pastes'
import { PastedTextPreview } from './PastedTextPreview'

interface Live {
  model: string | null
  handle: string
  summary: { id?: string | null; title: string; project: string; branch: string | null; directory: string }
  entries: t.Entry[]
  turns: Turns
  todos: TodoRow[]
  quarantine: Shown[]
  phase: Waiting | null
  /** When a failed request waiting to be sent again will be, while the phase is `reconnecting` (VIEW-43). */
  retry?: RetryDue | null
  checking: Checking | null
  /** Whether the running work is a check of the goal rather than a turn (GOAL-3). */
  goalChecking?: boolean
  hook: Hook | null
  composing: string | null
  thinking: string
  showThinking?: boolean
  thinkingSeen?: boolean
  contextTokens?: number
  archived?: number
  tokens: number
  running: boolean
  askingTrust: string | null
  forkedFrom: { directory: string; id: string; title: string; prompt: number } | null
  focus: number | null
  autoVetting?: boolean
  permissionMode: PermissionMode
  bypassReachable: boolean
  sandboxMode: SandboxMode
  trustRemembered?: KeptTrust | null
  rules?: SettingsRules | null
  /** The questions asked after trust, while one is out, and the directories that could not be opened. */
  rulesQuestion?: RulesQuestion | null
  folderQuestion?: FolderQuestion | null
  sharedSkillsQuestion?: SharedSkillsQuestion | null
  foldersRefused?: RefusedFolder[]
  /** The points this session can be put back to, newest first. */
  rewind?: RewindPoint[]
  sendRefused?: string | null
  staging?: Staging
  enhancement?: Enhancement
  /** A Hand Off to New Chat… request that is out, or a brief armed in the box (SESSION-34). */
  handoff?: Handoff | null
  /** The chat this one was handed off from (SESSION-34). */
  handedOffFrom?: { id: string; title: string } | null
  /** What a resumed session left open (OPEN-6). */
  openLoops?: string | null
}

/**
 * How an answer travels back up.
 *
 * The kind rides along with the id: the reply goes to a different method per question, and
 * the card that drew the question is the only thing that knows which one it was.
 */
export type Answer = (
  kind: t.Asked,
  request: number,
  approve: boolean,
  remember?: boolean,
  /** Words sent with a plain yes or no to a write, a run or a call (PROMPT-12). */
  note?: string,
) => void

/** How a series of answers travels back up. */
export type AnswerQuestions = (request: number, answers: AskAnswer[]) => void

interface Props {
  onAudit: OpenAudit
  onTurnDisclosure: (turn: number, field: TurnDisclosure, open: boolean) => void
  attachments: FileAttachment[]
  onAttach: () => void
  onRemoveAttachment: (id: string) => void
  /** Record what a drop or a paste staged in a session's composer. */
  onStaging: (session: string, staging: Staging) => void
  backendReady: boolean | null
  onCheckBackend: () => void
  onDiagnostics: () => void
  onSetup: () => void
  /** A one-time note for this window, under the welcome's actions or docked on the composer. */
  notice?: React.ReactNode
  /** Optional Tip of the Day card shown on the welcome screen. */
  tipOfTheDay?: React.ReactNode
  /** Show or stop showing the model's thinking in this session (VIEW-34). */
  onThinking: (shown: boolean) => void
  storageKey: string
  onNew: (directory?: string) => void
  onQueue: () => void
  onInterject: () => void
  interjected: string[]
  /** Ask for the box to be made more specific (INPUT-50). */
  onEnhance: () => void
  onStopEnhance: () => void
  /** Escape over a rewrite: put back what was written, and say whether there was one. */
  onRestoreEnhanced: () => boolean
  onDismissEnhancement: () => void
  /** Stop a Hand Off to New Chat… request that is out (SESSION-34). */
  onStopHandoff: () => void
  /** Escape over an armed brief: drop it and put back what the box held. Says whether there was one. */
  onEscapeHandoff: () => boolean
  /** Drop the armed brief where the box is empty, or always where `force` is set. */
  onDropHandoff: (force?: boolean) => void
  queued: QueuedRow[]
  queuePaused: boolean
  onResumeQueued: () => void
  onRemoveQueued: (index: number) => void
  onDismissRefusal: () => void
  live: Live | null
  /** A saved manifest run being read. Drawn in place of a session, which it is not. */
  reading?: SavedRun | null
  /** The bot whose session this is, if one is. Its name is what the header says instead of a title. */
  bot: Bot | null
  /** Whether the open conversation is a bot's, whose own replies carry no definition label (MEMORY-10). */
  botChat: boolean
  /** What that bot is doing, for its face in the header. Derived in `App`, where the turn is known. */
  doing: Doing
  pending: t.Asking | null
  problem: string | null
  /** Show a problem in the error toast, which stays until it is dismissed. */
  onProblem: (problem: string) => void
  collapsed: Record<Side, boolean>
  onToggle: (side: Side) => void
  /** Background sessions waiting on the reader, for the folded session list's toggle. */
  attention: number
  /** The composer's text, owned by `App` so the Send menu item can be grey when it is empty. */
  draft: string
  onDraft: (draft: string) => void
  onModel: (model: string, scope: 'every' | 'conversation') => void
  onMode: (mode: PermissionMode) => void
  onSandbox: (mode: SandboxMode) => void
  onSubmit: () => void
  onCancel: () => void
  onDecide: Answer
  onAnswer: AnswerQuestions
  /** Begin a session from what was said before a named prompt. */
  onFork: (id: string) => void
  /** Ask to put the session back `steps` turns. */
  onRewind: (steps: number) => void
  /** Show the session this one was forked out of, at the prompt it was cut in front of. */
  onOpenParent: () => void
  /** Said once the marked prompt has been scrolled to, so the mark can be let go of. */
  onFocused: () => void
  /** Whether there is any conversation to write down. */
  canExport: boolean
  /** Whether an export will carry the tool calls as well as the conversation. */
  includeTools: boolean
  onToggleTools: () => void
  onExport: (format: ExportFormat) => void
  /** The kept yes about this directory as Permissions last read it, which another session may have changed. */
  onTrustRemembered: (session: string, kept: KeptTrust | null) => void
  /** A bot's earlier conversations, shown in place of a conversation when asked for. */
  botView?: { bot: Bot; history: BotConversation[] } | null
  onOpenBotConversation: (bot: Bot, summary: SessionSummary) => void
  /** Show the open bot's earlier conversations. */
  onEarlier: (bot: Bot) => void
  /** Go back from the earlier conversations to the bot's current one. */
  onBackToBot: (bot: Bot) => void
  /** Every bot, for the faces over summoned replies and the bots the `@` list offers (MEMORY-14). */
  bots: Bot[]
  /** Which bot answered which summoned turn, as the main process recorded it. */
  summons: Summon[]
  /** Open the conversation a "Replied to" card names, at the summoned prompt. */
  onOpenSummon: (summon: Summon) => void
  /** The composer's footer for the open conversation: its project and branch. */
  footer?: ComposerFooterProps
  /** Whether the open conversation runs in a bot's home folder, which has no project to show. */
  noProject: boolean
  /** Ask for a folder to open beside the project, through the main process's picker (TRUST-9). */
  onAddFolder?: () => void
}

/** Dispatched on `document` by the View menu's Find item. */
export const FIND_EVENT = 'bravebot:find'
/** Dispatched on `document` by the View menu's Focus Composer item. */
export const FOCUS_COMPOSER_EVENT = 'bravebot:focus-composer'

/**
 * Run something once a menu has finished closing.
 *
 * A dialog opened from a menu item remembers what had focus to give it back on close. Opened in
 * the click, that is the item, which is gone by then; a tick later it is the menu's trigger.
 */
const afterMenu = (open: () => void): void => { setTimeout(open, 0) }

/**
 * The find bar's field.
 *
 * Keys are read by a listener on the host rather than through Leo's `onKeyDown`, whose handler is
 * the one from the first render and would step through the matches of the first query typed. Leo
 * re-dispatches the key on the host as an event that carries the keyboard event in `innerEvent`.
 */
function FindInput({ query, onQuery, onClose, onStep }: {
  query: string
  onQuery: (query: string) => void
  onClose: () => void
  onStep: (back: boolean) => void
}): React.JSX.Element {
  const host = useRef<HTMLElement>(null)
  const latest = useRef({ onClose, onStep })
  latest.current = { onClose, onStep }
  useEffect(() => {
    const element = host.current
    if (!element) return
    const key = (heard: Event) => {
      const event = ((heard as Event & { innerEvent?: KeyboardEvent }).innerEvent ?? heard) as KeyboardEvent
      if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); latest.current.onClose() }
      if (event.key === 'Enter') { event.preventDefault(); latest.current.onStep(event.shiftKey) }
    }
    element.addEventListener('keydown', key)
    return () => element.removeEventListener('keydown', key)
  }, [])
  return (
    <Input ref={host} autofocus type="search" size="small" className="find-input" aria-label="Find in conversation"
      placeholder="Find in conversation" value={query} onInput={({ value }) => onQuery(value)}>
      <Icon name="search" slot="left-icon" />
    </Input>
  )
}

/**
 * The control that folds one side column away.
 *
 * Both toggles live here, in the middle column's header, rather than each sitting in the
 * column it controls. A button that moved when its column folded would be unmounted and
 * mounted somewhere else — which drops keyboard focus to nothing, with no shortcut to get
 * back — and would read to a screen reader as a new control rather than as the same one
 * changing state.
 *
 * The name stays put and `aria-expanded` carries the state, which is the disclosure
 * pattern: a label that flipped between "Show" and "Hide" would say the state twice and
 * rename a button the moment it was pressed. The verb goes in the tooltip, which is for the
 * pointer. The mark swaps with that state: an open column shows the split it belongs to,
 * and a folded column shows the panel coming back.
 *
 * With the session list folded, the left toggle is the only place a background session can
 * ask for attention, so it carries a count of the ones waiting on an answer or an approval.
 */
function ColumnToggle({
  side,
  collapsed,
  onToggle,
  attention = 0,
}: {
  side: Side
  collapsed: boolean
  onToggle: (side: Side) => void
  attention?: number
}): React.JSX.Element {
  const what = side === 'left' ? 'the chat list' : 'the context panel'
  const label = side === 'left' ? 'Chat list' : 'Context panel'
  const controls = side === 'left' ? 'sessions-column' : 'context-column'
  const icon: IconName =
    side === 'left'
      ? collapsed
        ? 'browser-sidebar-off'
        : 'browser-sidebar'
      : collapsed
        ? 'browser-sidebar-right-off'
        : 'browser-sidebar-right'
  const waiting = collapsed && attention > 0
  const need = `${attention} ${attention === 1 ? 'chat needs' : 'chats need'} you`

  return (
    <span className={`fold-toggle-slot ${side}`}>
      <IconButton
        icon={icon}
        label={label}
        tooltip={`${collapsed ? 'Show' : 'Hide'} ${what}${waiting ? ` · ${need}` : ''}`}
        shortcut={side === 'left' ? '⌘⌥←' : '⌘⌥→'}
        description={waiting ? need : undefined}
        className={`fold-toggle ${side}`}
        expanded={!collapsed}
        controls={controls}
        onClick={() => onToggle(side)}
      />
      {waiting && <span className="attention-badge num" aria-hidden="true">{attention}</span>}
    </span>
  )
}

/** The middle column: the conversation, and everything the turn did inside it. */
export function Transcript({
  onAudit,
  onTurnDisclosure,
  attachments,
  onAttach,
  onRemoveAttachment,
  onStaging,
  backendReady,
  onCheckBackend,
  onDiagnostics,
  onSetup,
  notice,
  tipOfTheDay,
  onThinking,
  storageKey,
  onNew,
  onQueue,
  onInterject,
  interjected,
  onEnhance,
  onStopEnhance,
  onRestoreEnhanced,
  onDismissEnhancement,
  onStopHandoff,
  onEscapeHandoff,
  onDropHandoff,
  queued, queuePaused, onResumeQueued, onDismissRefusal,
  onRemoveQueued,
  live,
  bot,
  botChat,
  doing,
  pending,
  problem,
  onProblem,
  collapsed,
  onToggle,
  attention,
  draft,
  onDraft,
  onModel,
  onMode,
  onSandbox,
  onSubmit,
  reading,
  onCancel,
  onDecide,
  onAnswer,
  onFork,
  onRewind,
  onOpenParent,
  onFocused,
  canExport,
  includeTools,
  onToggleTools,
  onExport,
  onTrustRemembered,
  botView,
  onOpenBotConversation,
  onEarlier,
  onBackToBot,
  bots,
  summons,
  onOpenSummon,
  footer,
  noProject,
  onAddFolder,
}: Props): React.JSX.Element {
  const bottom = useRef<HTMLDivElement>(null)
  const marked = useRef<HTMLDivElement>(null)
  const scroller = useRef<HTMLDivElement>(null)
  const input = useRef<HTMLElement>(null)
  const following = useRef(true)
  const lastScroll = useRef(0)
  const scrollSave = useRef<ReturnType<typeof setTimeout> | null>(null)
  const [watches, setWatches] = useState(false)
  const [permissions, setPermissions] = useState(false)
  const [memories, setMemories] = useState(false)
  const [previewPath, setPreviewPath] = useState<string | null>(null)
  const [peeking, setPeeking] = useState<PastedText | null>(null)
  useEffect(() => {
    const preview = (event: Event) => setPreviewPath((event as CustomEvent<string>).detail)
    document.addEventListener('bravebot:preview-file', preview)
    return () => document.removeEventListener('bravebot:preview-file', preview)
  }, [])
  const [unseen, setUnseen] = useState(false)
  const [searching, setSearching] = useState(false)
  const [query, setQuery] = useState('')
  const [match, setMatch] = useState(0)
  const [recents, setRecents] = useState<string[]>([])
  const [dismissed, setDismissed] = useState<string | null>(null)
  useEffect(() => { if (problem === null) setDismissed(null) }, [problem])
  const closeFind = (): void => {
    setSearching(false)
    document.querySelector<HTMLElement>('.transcript-head .find-open')?.focus()
  }
  // While a question waits, every scroll the window starts is instant. An animated scroll carries
  // every row of a card across the window, and the card would count each one as read (PROMPT-4).
  // `instant` and not `auto`, so a `scroll-behavior` set on `.entries` cannot animate it. A ref, so
  // the handlers registered once read the question waiting now.
  const waiting = useRef(pending)
  waiting.current = pending
  const jump = (element: HTMLElement | null) => element?.scrollIntoView({ block: 'nearest',
    behavior: waiting.current ? 'instant' : window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' })
  const latest = () => { following.current = true; setUnseen(false); jump(bottom.current) }
  useEffect(() => { void window.bravebot.readRecents().then(setRecents).catch(() => {}) }, [live?.handle])
  useLayoutEffect(() => {
    const element = scroller.current
    if (!element) return
    const stored = conversationPreferences(storageKey).scroll
    element.scrollTop = stored ?? element.scrollHeight
    lastScroll.current = element.scrollTop
    following.current = element.scrollHeight - element.scrollTop - element.clientHeight < 80
    setUnseen(false)
    setQuery('')
    return () => {
      if (scrollSave.current) clearTimeout(scrollSave.current)
      if (storageKey) setConversation(storageKey, { scroll: lastScroll.current })
    }
  }, [storageKey, live?.handle])
  useEffect(() => {
    // The menu's ⌘F arrives as FIND_EVENT. The key is still heard here for a window whose menu
    // bar never sees it, which is every key a test types over CDP.
    const find = () => {
      setSearching(true)
      requestAnimationFrame(() => document.querySelector<HTMLElement>('.find-bar .find-input')?.focus())
    }
    const key = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'f') {
        event.preventDefault(); find()
      }
    }
    const composer = () => input.current?.focus()
    document.addEventListener('keydown', key)
    document.addEventListener(FIND_EVENT, find)
    document.addEventListener(FOCUS_COMPOSER_EVENT, composer)
    return () => {
      document.removeEventListener('keydown', key)
      document.removeEventListener(FIND_EVENT, find)
      document.removeEventListener(FOCUS_COMPOSER_EVENT, composer)
    }
  }, [])

  /**
   * Which row a fork link is pointing at, resolved from an ordinal over the prompts.
   *
   * The ordinal is the coordinate, not the id: ids are minted fresh each time a session is
   * opened, so nothing durable can name a row. Counting prompts is what both sides of a fork
   * agree on, and it is the same count the cut was made on.
   */
  useEffect(() => {
    const reveal = (event: Event) => {
      const id = (event as CustomEvent<string>).detail
      following.current = false
      requestAnimationFrame(() => {
        const element = scroller.current?.querySelector<HTMLElement>(`[data-entry-id="${id}"]`)
        if (element) jump(element.firstElementChild as HTMLElement ?? element)
      })
    }
    document.addEventListener('bravebot:reveal-entry', reveal)
    return () => document.removeEventListener('bravebot:reveal-entry', reveal)
  }, [])

  const focused = useMemo(() => {
    if (!live || live.focus === null) return null
    // Matched against the ordinal each prompt arrived with, not counted over the rows drawn: the
    // ordinal was minted by the agent over its own messages, and a count here would be a second
    // copy of that rule. A parent with fewer prompts than it had matches nothing, and the link
    // still opened the right session, which is the honest half of what it promised.
    return live.entries.find((entry) => entry.kind === 'user' && entry.prompt === live.focus)?.id ?? null
  }, [live])

  // Read inside the effect below rather than depended on, and that is the whole point: a
  // transcript follows the conversation, but one that has been *sent* somewhere must stay
  // where it was sent. As a dependency, letting go of the mark would count as a change and
  // drag the view to the bottom a second and a half after the link landed on the row.
  const focusRef = useRef<number | null>(null)
  focusRef.current = live?.focus ?? null

  // Stable, so the memoised list below is not re-drawn by a keystroke in the composer.
  const stableDisclosure = useEvent(onTurnDisclosure)
  const stableAudit = useEvent(onAudit)
  // A decision is the reader's turn done; the next thing they do is write, so the field is
  // where focus goes back to.
  const toComposer = (): void => { requestAnimationFrame(() => input.current?.focus()) }
  const stableDecide = useEvent((...args: Parameters<Answer>) => { onDecide(...args); toComposer() })
  const stableAnswer = useEvent((...args: Parameters<AnswerQuestions>) => { onAnswer(...args); toComposer() })
  const send = useEvent(() => { latest(); onSubmit(); toComposer() })
  const queue = useEvent(onQueue)
  const interject = useEvent(onInterject)
  const enhance = useEvent(onEnhance)
  const stopEnhance = useEvent(onStopEnhance)
  const restoreEnhanced = useEvent(onRestoreEnhanced)
  const dismissEnhancement = useEvent(onDismissEnhancement)
  const stopHandoff = useEvent(onStopHandoff)
  const escapeHandoff = useEvent(onEscapeHandoff)
  const dropHandoff = useEvent(onDropHandoff)
  const cancel = useEvent(onCancel)
  const draftChanged = useEvent(onDraft)
  const chooseModelFor = useEvent(onModel)
  const chooseMode = useEvent(onMode)
  const chooseSandbox = useEvent(onSandbox)
  const attach = useEvent(onAttach)
  const removeAttachment = useEvent(onRemoveAttachment)
  const removeStaged = useEvent((marker: string) => onDraft(withoutMarker(draft, marker)))
  const caret = (): number => input.current?.shadowRoot?.querySelector('textarea')?.selectionEnd ?? draft.length
  /** Put what a drop or a paste wrote into the draft, and the caret after it. */
  const restage = (handle: string, next: { staging: Staging; draft: string; caret: number }) => {
    onStaging(handle, next.staging)
    onDraft(next.draft)
    requestAnimationFrame(() => {
      input.current?.focus()
      const area = input.current?.shadowRoot?.querySelector('textarea')
      // A key typed before this frame has already put the caret where it belongs.
      if (area?.value === next.draft) area.setSelectionRange(next.caret, next.caret)
    })
  }
  const dropped = useEvent((drop: Drop) => {
    if (!live || drop.session !== live.handle) return
    const next = stageDrop(live.staging ?? EMPTY_STAGING, drop.outcomes, draft, caret())
    for (const left of next.skipped) {
      if (left.why === 'too-large') showToast('Too large to attach', left.note, 'note')
      else showToast(SKIPPED[left.why], left.name, 'note')
    }
    if (next.draft !== draft) restage(live.handle, next)
  })
  useEffect(() => window.bravebot.onDrop(dropped), [dropped])
  const pasted = useEvent((paste: Paste) => {
    if (!live || paste.session !== live.handle) return
    if (paste.outcome.kind === 'too-large') {
      showToast('Too large to paste', paste.outcome.note, 'note')
      return
    }
    if (paste.outcome.kind === 'unclean') {
      // A failure, so the error toast, which stays until dismissed. A second failure shows it again.
      setDismissed(null)
      onProblem('The paste could not be checked for hidden characters, so try pasting again.')
      return
    }
    if (paste.outcome.kind === 'text') {
      // The text the bridge cleaned (PASTE-10), written over the selection as the browser's paste would be.
      // The catalog note begins in lower case, as the terminal's status line shows it.
      const note = paste.outcome.note
      if (note) showToast('Paste cleaned', note.charAt(0).toUpperCase() + note.slice(1), 'note')
      // A long paste folds behind a marker, as one the browser was left to insert would have.
      const area = input.current?.shadowRoot?.querySelector('textarea')
      const start = area?.selectionStart ?? draft.length
      const end = area?.selectionEnd ?? start
      const staging = live.staging ?? EMPTY_STAGING
      const folds = stageText(staging, paste.outcome.text, draft, start, end)
      if (folds) {
        restage(live.handle, folds)
        return
      }
      const next = pasteText(draft, start, end, paste.outcome.text)
      if (next.draft !== draft) restage(live.handle, { staging, ...next })
      return
    }
    restage(live.handle, stagePaste(live.staging ?? EMPTY_STAGING, paste.outcome.picture, draft, caret()))
  })
  useEffect(() => window.bravebot.onPaste(pasted), [pasted])
  /** Fold a long text paste behind a marker. False for a short one, which the browser inserts. */
  const pastedText = useEvent((text: string): boolean => {
    if (!live) return false
    // A paste over a selection replaces it, as the browser's paste this one stands in for would.
    const area = input.current?.shadowRoot?.querySelector('textarea')
    const start = area?.selectionStart ?? draft.length
    const next = stageText(live.staging ?? EMPTY_STAGING, text, draft, start, area?.selectionEnd ?? start)
    if (!next) return false
    restage(live.handle, next)
    return true
  })
  /** Stage a bot picked from the `@` list to answer this message (MEMORY-14). */
  const summon = useEvent((picked: SummonedBot, taken: Taken) => {
    if (!live) return
    restage(live.handle, stageSummon(live.staging ?? EMPTY_STAGING, picked, taken))
  })
  /** Stage a definition picked from the `@` list to answer this message alone (ADDRESS-2). */
  const address = useEvent((picked: AddressedDefinition, taken: Taken) => {
    if (!live) return
    restage(live.handle, stageDefinition(live.staging ?? EMPTY_STAGING, picked, taken))
  })
  // The bots a message here may summon: every one in use but the one whose conversation this is.
  const summonable = useMemo(() => bots
    .filter((each) => each.retired === 0 && each.slug !== bot?.slug)
    .map((each) => ({ slug: each.slug, name: each.name, avatar: each.avatar })), [bots, bot?.slug])
  const faces = useMemo(() => new Map(bots.map((each) => [each.slug, { name: each.name, avatar: each.avatar }])), [bots])
  // In a bot's own conversation, its replies elsewhere, each placed after the turn its
  // conversation had reached when it was summoned.
  const cards = useMemo(() => bot && live && live.summary.directory === bot.home
    ? placeCards(summons, bot.slug, live.summary.id ?? null, live.entries)
    : null, [bot, live?.summary.directory, live?.summary.id, live?.entries, summons])
  const openSummon = useEvent(onOpenSummon)
  // A reopened conversation's prompts are marked with the bots that answered them from the main
  // process's record, which is the only place that survives the window.
  const recorded = useMemo(() => summonedIn(summons, live?.summary.id ? { directory: live.summary.directory, id: live.summary.id } : null),
    [summons, live?.summary.directory, live?.summary.id])
  const entries = useMemo(() => live ? t.summonedAt(live.entries, recorded) : NO_ENTRIES, [live?.entries, recorded])
  // Nothing said yet, nothing running and no reply from elsewhere to show: the composer is the
  // whole of the page.
  // A mode's notice is not something said: it stands with the notes over the composer while the mode
  // holds, and is a line of the transcript from the first message on.
  const fresh = !!live && t.nothingSaid(live.entries) && !live.running && !(cards && (cards.end.length > 0 || cards.before.size > 0))
  // The mode notice drawn over the composer of a fresh session, which is its last entry while bypass holds.
  const freshNotice = fresh && live.permissionMode === 'bypass' ? live.entries.at(-1) : undefined
  // Find searches the entries drawn, so it counts nothing it cannot jump to.
  const matches = useMemo(() => {
    if (!query.trim()) return []
    return t.drawnEntries(live?.entries ?? [], fresh, freshNotice).filter((entry) => t.searchableText(entry).toLowerCase().includes(query.toLowerCase())).map((entry) => entry.id)
  }, [query, live?.entries, fresh, freshNotice])
  useEffect(() => {
    const id = matches[match % (matches.length || 1)]
    if (id) document.dispatchEvent(new CustomEvent('bravebot:reveal-entry', { detail: id }))
    if (id) jump(scroller.current?.querySelector<HTMLElement>(`[data-entry-id="${id}"]`)?.firstElementChild as HTMLElement | null)
  }, [match, matches])
  // The face over the working row is the bot answering the turn that runs: the one summoned for
  // its prompt where there is one. A turn addressed to a definition is not the bot's, and a
  // definition has no face, so its working row has none.
  const answering = useMemo(() => {
    const slug = live?.running ? t.summonedFor(entries) : undefined
    if (slug === undefined && live?.running && t.addressedFor(entries) !== undefined) return null
    return slug ? faces.get(slug) ?? null : bot
  }, [live?.running, entries, faces, bot])
  // A plan card waiting for its answer, during which the working row is not shown.
  const awaitingPlan = useMemo(() => entries.some((entry) => entry.kind === 'manifest' && entry.decision === null), [entries])
  // Made again only when the session or whether it is busy changes, so the memoised composer is
  // not drawn again for it. A line `/after` holds waits for a running turn and for queued lines.
  const loopsBusy = Boolean(live?.running) || queued.length > 0
  const loopRow = useMemo(() => live ? <LoopStatus session={live.handle} busy={loopsBusy} /> : null, [live?.handle, loopsBusy])
  // Entered and left once per element crossed, so counted rather than toggled.
  const dragDepth = useRef(0)
  const [dragging, setDragging] = useState(false)
  const carriesFiles = (event: React.DragEvent): boolean => event.dataTransfer.types.includes('Files')
  const preview = useEvent((path: string) => setPreviewPath(path))
  /** Open a folded paste whole. The viewer holds a copy, so the draft and the staging stay as they are (PASTE-13). */
  const peek = useEvent((marker: string) => {
    const item = live?.staging?.staged.find((entry) => entry.via === 'text' && entry.marker === marker)
    if (item?.via === 'text') setPeeking({ ...item.pasted })
  })
  const resumeQueued = useEvent(onResumeQueued)
  const removeQueued = useEvent(onRemoveQueued)
  const dismissRefusal = useEvent(onDismissRefusal)
  const setup = useEvent(onSetup)
  const checkBackend = useEvent(onCheckBackend)
  const diagnostics = useEvent(onDiagnostics)
  const stableFork = useEvent(onFork)
  const stableRewind = useEvent(onRewind)
  const recover = useEvent(() => {
    onDraft((draft.trim() ? `${draft}\n\n` : '') + 'Continue the previous task from the current project state. First check which actions already completed; do not repeat successful commands or writes. Resolve the last error before proceeding.')
    input.current?.focus()
  })
  const chooseModel = useEvent(() => {
    (document.querySelector('.composer .model-trigger') as HTMLButtonElement | null)?.click()
  })

  // The fixed name takes focus where there is no menu left to open, and its tooltip says why.
  const chooseAgent = useEvent(() => {
    const menu = document.querySelector<HTMLElement>('.composer .agent-trigger')
    if (menu) menu.click()
    else document.querySelector<HTMLElement>('.composer .agent-fixed')?.focus()
  })
  const agentRefused = useEvent((reason: string) => {
    // A second refusal in the same words shows the toast again.
    setDismissed(null)
    onProblem(reason)
  })

  const activitySnapshot = useRef<{ handle?: string; entries?: t.Entry[]; phase?: Waiting | null }>({})
  useEffect(() => {
    const previous = activitySnapshot.current
    activitySnapshot.current = { handle: live?.handle, entries: live?.entries, phase: live?.phase }
    if (previous.handle !== live?.handle || focusRef.current !== null) return
    if (previous.entries === live?.entries && previous.phase === live?.phase) return
    if (following.current) jump(bottom.current)
    else setUnseen(true)
  }, [live?.handle, live?.entries, live?.phase])

  // The thinking tail grows under the working row without adding an entry, so a reader at the
  // bottom is carried down with it. It is never counted as something unseen: it is not an entry,
  // and it goes when the round does.
  useEffect(() => {
    // Instant: a frame arrives many times a second, and a smooth scroll begun for each interrupts the last.
    if (live?.showThinking && live.thinking !== '' && following.current && focusRef.current === null) bottom.current?.scrollIntoView({ block: 'nearest', behavior: 'auto' })
  }, [live?.showThinking, live?.thinking])

  useEffect(() => {
    if (!focused) return
    // Instant, unlike the bottom-follow above. A smooth scroll is right for a transcript
    // growing under you and wrong for a link: it can be hundreds of lines to travel, and a
    // reader watching the intervening session fly past has been shown the journey rather than
    // the place they asked for.
    // The row inside the wrapper, not the wrapper: `.entry-hit` is `display: contents`, so it
    // has no box of its own — and an element with no box cannot be scrolled to. The same
    // reason `.entry-hit.focused` paints its child rather than itself.
    marked.current?.firstElementChild?.scrollIntoView({ behavior: 'auto', block: 'center' })
    // Let go of the mark rather than leaving it: it says "this is the row you asked for", and
    // a row that keeps saying that is a row that looks selected.
    const timer = setTimeout(onFocused, 1600)
    return () => clearTimeout(timer)
  }, [focused, onFocused])

  // The header is outside this branch on purpose. It carries the fold toggles and the
  // window's drag strip, and with no session open there would otherwise be neither: a
  // sessions column folded shut here could not be brought back, and the state outlives the
  // launch that caused it.
  const viewing = !live && !reading ? botView ?? null : null
  // The search belongs to what is on screen: a bot's page filters its list, a conversation finds
  // in its transcript. Moving between them closes it.
  useEffect(() => { setSearching(false) }, [viewing?.bot.slug, live?.handle])
  // The right toggle goes with the column, and a window with nothing open, which is not a bot's
  // page either, has none (`.app.no-session`).
  const contextless = !live && !botView
  const head = (
    <header className="transcript-head">
      <div className="drag" />
      <div className="head-row">
        <ColumnToggle side="left" collapsed={collapsed.left} onToggle={onToggle} attention={attention} />
        {/* Rendered even with nothing to name: it is what holds the two toggles at
            opposite ends of the header, and without it they collect in the corner. */}
        <div className="head-titles">
          {!live && reading && (
            <>
              <span className="where" data-tooltip={reading.record.directory}>
                <Label color="neutral"><Icon name="folder-open" slot="icon-before" />{projectLabel(reading.record.directory)}</Label>
              </span>
              <h1>{reading.record.title}</h1>
              <span className="plan-run-chip">Plan run</span>
            </>
          )}
          {viewing && (
            <>
              <IconButton icon="arrow-left" label={`Back to ${viewing.bot.name}`} tooltip={`Back to the conversation with ${viewing.bot.name}`}
                className="earlier-back" data-test="earlier-back" onClick={() => onBackToBot(viewing.bot)} />
              <BotAvatar seed={viewing.bot.avatar} size={16} doing="open" />
              <h1>{viewing.bot.name}</h1>
            </>
          )}
          {live && (
            <>
              {/* A bot's conversation carries its face, so whose it is reads before what it is
                  about. The project chip names the folder; its tooltip is the whole path, the half
                  that says which copy of a project this is. */}
              {bot && <BotAvatar seed={bot.avatar} size={16} doing={doing} />}
              {!noProject && (
                <span className="where" data-tooltip={live.summary.directory}>
                  <Label color="neutral"><Icon name="folder-open" slot="icon-before" />{projectLabel(live.summary.directory)}</Label>
                </span>
              )}
              <h1>{live.summary.title}</h1>
              {live.autoVetting && !noProject && (
                <span className="vetting-chip" tabIndex={0}
                  data-tooltip="Auto-vetting is on: a check that finds nothing reads content to the model without asking you.">
                  <Label color="green" mode="outline"><Icon name="shield-done" slot="icon-before" />Vetting on</Label>
                </span>
              )}
            </>
          )}
        </div>
        {viewing && <div className="conversation-toolbar">
          <IconButton icon="search" label="Search conversations" tooltip="Search conversations" pressed={searching}
            className="find-open" onClick={() => setSearching((value) => !value)} />
        </div>}
        {live && <div className="conversation-toolbar">
          {bot && <IconButton icon="history" label="Earlier conversations" tooltip={`${bot.name}’s earlier conversations`}
            className="earlier-open" data-test="earlier-conversations" onClick={() => onEarlier(bot)} />}
          <IconButton icon="search" label="Find" tooltip="Find in conversation" shortcut="⌘F" pressed={searching}
            className="find-open" onClick={() => setSearching((value) => !value)} />
          <ExportMenu canExport={canExport} includeTools={includeTools} onToggleTools={onToggleTools} onExport={onExport} />
          <IconMenu icon="more-vertical" label="More" tooltip={false} className="conversation-more" data-test="conversation-more">
            <leo-menu-item onClick={() => afterMenu(() => setPermissions(true))}>
              <span className="menu-icon-row"><Icon name="shield-done" />Permissions…</span>
            </leo-menu-item>
            <leo-menu-item data-test="memories-open" onClick={() => afterMenu(() => setMemories(true))}>
              <span className="menu-icon-row"><Icon name="file-text" />Memories…</span>
            </leo-menu-item>
            <leo-menu-item onClick={() => afterMenu(() => setWatches(true))}>
              <span className="menu-icon-row"><Icon name="eye-on" />File watches…</span>
            </leo-menu-item>
            {/* Greyed while a turn runs, which the agent refuses anyway, with the reason under it:
                a greyed item draws no tooltip. */}
            {onAddFolder && !noProject && (
              <leo-menu-item aria-disabled={live.running ? 'true' : undefined} data-test="add-folder"
                onClick={() => { if (!live.running) afterMenu(onAddFolder) }}>
                <span className="menu-icon-row"><Icon name="folder-new" />
                  <span className="menu-text">
                    <span className="menu-title">{words.uiFoldersAdd()}</span>
                    {live.running && <span className="menu-subtitle">{words.uiFoldersWait()}</span>}
                  </span>
                </span>
              </leo-menu-item>
            )}
          </IconMenu>
        </div>}
        {!contextless && <ColumnToggle side="right" collapsed={collapsed.right} onToggle={onToggle} />}
      </div>
    </header>
  )

  const findBar = searching && live && (
    <div className="find-bar" role="search" data-test="find-bar">
      <FindInput query={query} onQuery={(value) => { setQuery(value); setMatch(0) }}
        onClose={closeFind}
        onStep={(back) => setMatch((n) => n + (back ? matches.length - 1 : 1))} />
      <span className="find-count num" role="status">{matches.length ? `${match % matches.length + 1} of ${matches.length}` : query ? 'No matches' : ''}</span>
      <IconButton icon="carat-up" label="Previous match" shortcut="⇧↩" size="tiny" disabled={!matches.length} onClick={() => setMatch((n) => n + matches.length - 1)} />
      <IconButton icon="carat-down" label="Next match" shortcut="↩" size="tiny" disabled={!matches.length} onClick={() => setMatch((n) => n + 1)} />
      <IconButton icon="close" label="Close search" shortcut="⎋" size="tiny" onClick={closeFind} />
    </div>
  )

  const toast = problem && problem !== dismissed && (
    <Alert type="error" isToast className="problem-toast" role="alert" data-test="problem-toast">
      <Icon name="warning-circle-filled" slot="icon" />
      <span slot="title">Something went wrong</span>
      <span className="problem-text">{problem}</span>
      <Button slot="content-after" kind="plain-faint" fab aria-label="Dismiss" data-test="problem-dismiss" onClick={() => setDismissed(problem)}>
        <Icon name="close" />
      </Button>
    </Alert>
  )

  if (!live && reading) {
    return (
      <main className="transcript run-record">
        {head}
        <div className="toast-stack">{toast}<Toasts /></div>
        <div className="entries">
          <RunRecord run={reading} onNew={onNew} />
        </div>
      </main>
    )
  }


  if (!live && viewing) {
    return (
      <main className="transcript bot-view">
        {head}
        <BotView
          notices={<>{toast}<Toasts /></>}
          bot={viewing.bot}
          history={viewing.history}
          filtering={searching}
          onOpen={(summary) => onOpenBotConversation(viewing.bot, summary)}
        />
      </main>
    )
  }

  if (!live) {
    return (
      <main className="transcript empty-state">
        {head}
        <div className="toast-stack">{toast}<Toasts /></div>
        <div className="empty-body">
          <div className="welcome">
            <img className="welcome-mark" src="./app-icon.svg" alt="" />
            <h1>What should we build?</h1>
            <p className="welcome-lede">Open a project to work with an agent in it. Changes and approvals stay in the conversation.</p>
            <div className="welcome-actions">
              <Button kind="filled" size="medium" className="welcome-open" onClick={() => onNew()} data-test="open-project">
                <Icon name="folder-open" slot="icon-before" />Open project
              </Button>
              <kbd className="welcome-shortcut">⌘N</kbd>
            </div>
            {notice}
            {backendReady === false && <BackendTray onSetup={setup} onCheckBackend={checkBackend} onDiagnostics={diagnostics} />}
            {tipOfTheDay}
            {!!recents.length && (
              <section className="welcome-recents" aria-labelledby="welcome-recents-title">
                <h2 id="welcome-recents-title" className="bot-view-title">Recent projects</h2>
                <div className="bot-conversations">
                  {recents.slice(0, 5).map((directory) => (
                    <button key={directory} type="button" className="bot-history-row" onClick={() => onNew(directory)}>
                      <span className="session-title"><span className="session-name">{projectLabel(directory)}</span></span>
                      <span className="session-where" data-tooltip={directory}>{directory}</span>
                    </button>
                  ))}
                </div>
              </section>
            )}
          </div>
        </div>
      </main>
    )
  }

  return (
    <main className={`transcript${fresh ? ' fresh' : ''}`} data-drop-session={live.handle}
      onDragEnter={(event) => { if (carriesFiles(event) && ++dragDepth.current === 1) setDragging(true) }}
      onDragLeave={(event) => { if (carriesFiles(event) && --dragDepth.current === 0) setDragging(false) }}
      onDrop={() => { dragDepth.current = 0; setDragging(false) }}>
      {dragging && (
        <div className="drop-target" data-test="drop-target" data-veil="own" aria-hidden="true">
          <Icon name="attachment" />
          <span className="drop-target-title">Drop files to attach</span>
          <span className="drop-target-note"><Icon name="warning-triangle-outline" />Sent with your message as trusted context</span>
        </div>
      )}
      {head}
      {findBar}

      <div className="entries" ref={scroller} onScroll={(event) => {
        const element = event.currentTarget
        lastScroll.current = element.scrollTop
        if (scrollSave.current) clearTimeout(scrollSave.current)
        scrollSave.current = setTimeout(() => { if (storageKey) setConversation(storageKey, { scroll: lastScroll.current }) }, 180)
        following.current = element.scrollHeight - element.scrollTop - element.clientHeight < 80
        if (following.current) setUnseen(false)
      }}>
        {fresh && (
          <div className="fresh-greeting">
            {bot && noProject ? (
              <div className="bot-first-hero" data-test="bot-greeting">
                <BotAvatar seed={bot.avatar} size={160} doing="open" />
                <h1>Talk to {bot.name}</h1>
                <p>Type @ to bring in another bot, or summon {bot.name} from a project’s chat to work there.</p>
              </div>
            ) : noProject ? <>
              <h1>Ready</h1>
              <p>This conversation has no project.</p>
            </> : <>
              <h1>Ready in {footer?.choices
                ? <ProjectMenu directory={footer.directory} choices={footer.choices} onChoose={footer.onChoose} disabled={live.running} variant="title" />
                : <span className="fresh-project">{projectLabel(live.summary.directory)}</span>}</h1>
              <p>Ask for a change, a review or an explanation. {live.permissionMode === 'bypass'
                ? 'Bypass is on, so writes and commands run without asking you, except a command that asks to run outside the sandbox.'
                : 'Nothing is written without your approval.'}</p>
            </>}
          </div>
        )}
        <SessionNotices
          forkedFrom={live.forkedFrom}
          handedOffFrom={live.handedOffFrom ?? null}
          openLoops={live.openLoops ?? null}
          kept={live.trustRemembered ?? null}
          vetting={live.autoVetting === true}
          modeNotice={freshNotice}
          rules={live.rules ?? null}
          refused={live.foldersRefused ?? []}
          onOpenParent={onOpenParent}
          onManage={() => setPermissions(true)}
        />
        <EntryList
          entries={fresh ? NO_ENTRIES : entries}
          turns={live.turns}
          running={live.running}
          focused={focused}
          matched={matches[match % (matches.length || 1)] ?? null}
          marked={marked}
          onTurnDisclosure={stableDisclosure}
          onAudit={stableAudit}
          onRecover={recover}
          onChooseModel={chooseModel}
          onChooseAgent={chooseAgent}
          onSettings={setup}
          onDecide={stableDecide}
          onAnswer={stableAnswer}
          onFork={stableFork}
          rewind={live.rewind ?? NO_POINTS}
          onRewind={stableRewind}
          faces={faces}
          botChat={botChat}
          cards={cards}
          onOpenSummon={openSummon}
        />

        {/* Not while a plan card waits for its answer: nothing is under way until it is given. */}
        {live.running && !awaitingPlan && (
          <WorkingRow
            key={live.handle}
            bot={answering}
            // A goal's check has its own word, and writes no reply, so it shows no token count.
            word={live.goalChecking ? () => GOAL_CHECK_WORD : (now) => workingWord(live.phase, live.checking, live.composing, live.hook, live.retry ?? null, now)}
            tokens={live.goalChecking ? 0 : live.tokens}
            turn={Object.values(live.turns).filter((turn) => turn.status === 'running').at(-1)?.turn ?? null}
            onAudit={onAudit}
            thinking={live.thinking}
            showThinking={live.showThinking === true}
            offerThinking={live.thinkingSeen === true || live.showThinking === true}
            onThinking={onThinking}
          />
        )}
        <div ref={bottom} />
      </div>

      <div className="composer-dock" data-veil="before">
        <div className="dock-float">
          {/* Kept in the tree while empty, so what arrives in it is announced. */}
          <div className="attention-pills" aria-live="polite">
            {pending && (
              <button type="button" className="attention-pill warning pending-jump" data-tooltip={waitingOn(pending.kind)} onClick={() => {
                document.dispatchEvent(new CustomEvent('bravebot:reveal-entry', { detail: pending.id }))
                const element = scroller.current?.querySelector<HTMLElement>(`[data-entry-id="${pending.id}"]`)
                jump(element ?? bottom.current)
              }}>
                {pending.kind === 'ask' ? 'Answer needed' : 'Approval needed'}<Icon name="arrow-up" />
              </button>
            )}
            {unseen && (
              <button type="button" className="attention-pill" onClick={latest}>
                Jump to latest<Icon name="arrow-down" />
              </button>
            )}
          </div>
          {toast}<Toasts />
        </div>
        <Composer
          input={input}
          session={live.handle}
          model={live.model}
          running={live.running}
          askingTrust={firstAsked(live) !== null}
          waiting={waitingWords(firstAsked(live))}
          compacting={live.phase === 'compacting'}
          contextTokens={live.contextTokens}
          archived={live.archived}
          pending={!!pending}
          scope={bot ? 'bot' : 'conversation'}
          botChat={botChat}
          onAgentRefused={agentRefused}
          draft={draft}
          onDraft={draftChanged}
          onSend={send}
          onQueue={queue}
          onInterject={interject}
          interjected={interjected}
          enhancement={live.enhancement}
          onEnhance={enhance}
          onStopEnhance={stopEnhance}
          onRestoreEnhanced={restoreEnhanced}
          onDismissEnhancement={dismissEnhancement}
          handoff={live.handoff ?? null}
          onStopHandoff={stopHandoff}
          onEscapeHandoff={escapeHandoff}
          onDropHandoff={dropHandoff}
          onCancel={cancel}
          onModel={chooseModelFor}
          permissionMode={live.permissionMode}
          onMode={chooseMode}
          bypassReachable={live.bypassReachable}
          sandboxMode={live.sandboxMode}
          onSandbox={chooseSandbox}
          attachments={attachments}
          onAttach={attach}
          onRemoveAttachment={removeAttachment}
          staged={named(live.staging, draft)}
          onRemoveStaged={removeStaged}
          onPasteText={pastedText}
          summonable={summonable}
          onSummon={summon}
          onAddress={address}
          onPreview={preview}
          onPeek={peek}
          queued={queued}
          queuePaused={queuePaused}
          onResumeQueued={resumeQueued}
          refusal={live.sendRefused ?? null}
          onDismissRefusal={dismissRefusal}
          onRemoveQueued={removeQueued}
          backendReady={backendReady}
          onSetup={setup}
          onCheckBackend={checkBackend}
          onDiagnostics={diagnostics}
          notice={notice}
          loops={loopRow}
          footer={footer}
        />
      </div>
      {/* Takes the space under a fresh session's composer, which holds it in the middle of the
          column; it gives the space up when the first message is sent. */}
      <div className="composer-spacer" aria-hidden="true" />
      {watches && <Watches session={live.handle} onClose={() => setWatches(false)} />}
      {permissions && <Permissions session={live.handle} onClose={() => setPermissions(false)} onRemembered={(kept) => onTrustRemembered(live.handle, kept)} />}
      {memories && <Memories session={live.handle} onClose={() => setMemories(false)} />}
      {previewPath && <FilePreview session={live.handle} path={previewPath} onClose={() => setPreviewPath(null)} />}
      {peeking && <PastedTextPreview pasted={peeking} onClose={() => setPeeking(null)} />}
    </main>
  )
}

/**
 * What the window says about a dropped file it left out, above the file's name. One too large to
 * carry is told in the bridge's note instead, which names the file and says its size and the cap.
 */
const SKIPPED: Record<'folder' | 'unreadable', string> = {
  folder: 'Folders are not attached',
  unreadable: 'Could not attach a dropped file',
}


/** The three files a conversation can become. Ordered plainest first. */
const FORMATS: readonly { id: ExportFormat; label: string; detail: string; icon: IconName }[] = [
  { id: 'txt', label: 'Plain Text', detail: '.txt', icon: 'file-text' },
  { id: 'md', label: 'Markdown', detail: '.md', icon: 'file-code' },
  { id: 'pdf', label: 'PDF', detail: '.pdf', icon: 'file-text' },
]

/**
 * The control that writes the conversation to a file.
 *
 * The whole button opens the menu rather than a split control like `NewSession`'s. That one
 * splits because opening a folder picker is overwhelmingly the common case and the recents
 * list is the exception; here there is no format worth guessing at, and a button that
 * exported a `.txt` because somebody clicked slightly to the left would be worse than one
 * that always asks.
 */
function ExportMenu({
  canExport,
  includeTools,
  onToggleTools,
  onExport,
}: {
  canExport: boolean
  includeTools: boolean
  onToggleTools: () => void
  onExport: (format: ExportFormat) => void
}): React.JSX.Element {
  return (
    <IconMenu icon="download" label="Export" tooltip={canExport ? 'Export conversation' : 'Nothing has been said yet'}
      disabled={!canExport} className="export-menu" triggerClassName="export-open">
      {/* What the file will contain, asked above what it will be called. A native save
          panel takes no controls of ours, so the question lives here, ticked or not, and
          the File menu carries the same row: see `session.export-tools` in
          `shared/commands.ts`. The tick is the state; a second line would say it twice.
          Choosing it closes the menu, the way a checkable menu item does. */}
      <leo-menu-item className="export-tools" data-role="menuitemcheckbox" aria-checked={includeTools ? 'true' : 'false'} onClick={() => onToggleTools()}>
        <span className="menu-icon-row">
          Include Tool Calls
          <span className="menu-check" aria-hidden="true">{includeTools && <Icon name="check-normal" />}</span>
        </span>
      </leo-menu-item>
      <hr />
      {FORMATS.map((format) => (
        <leo-menu-item key={format.id} onClick={() => onExport(format.id)}>
          <span className="menu-icon-row">
            <Icon name={format.icon} />
            <span className="export-format">{format.label} <span className="menu-detail">({format.detail})</span></span>
          </span>
        </leo-menu-item>
      ))}
    </IconMenu>
  )
}

/** The working row's word while the goal is out to the judge. */
export const GOAL_CHECK_WORD = 'Checking whether the goal is met'

/** The mark of each kind of goal notice (`GoalTone`). */
export const GOAL_ICONS: Record<GoalTone, IconName> = {
  plain: 'flag',
  met: 'check-circle-filled',
  warning: 'warning-triangle-outline',
  paused: 'pause-circle',
  refused: 'warning-triangle-outline',
}

/**
 * A goal sentence with each whole command it names drawn as one code span, every time it appears.
 * The commands are a fixed list, found where they stand, as `FailureSentence` finds its one.
 */
export function GoalSentence({ text }: { text: string }): React.JSX.Element {
  const parts: React.ReactNode[] = []
  let at = 0
  while (at < text.length) {
    let next = -1
    let found = ''
    for (const command of GOAL_COMMANDS) {
      const index = text.indexOf(command, at)
      if (index >= 0 && (next < 0 || index < next)) { next = index; found = command }
    }
    if (next < 0) break
    parts.push(text.slice(at, next), <code key={next}>{found}</code>)
    at = next + found.length
  }
  parts.push(text.slice(at))
  return <>{parts}</>
}

function phaseWord(phase: Waiting): string {
  // The agent's own words, so the two interfaces say the same thing about the same wait.
  if (phase === 'starting-servers') return 'Starting MCP servers'
  return phase === 'planning'
    ? 'Planning'
    : phase === 'thinking'
      ? 'Thinking'
      : phase === 'compacting'
        ? 'Compacting'
        : 'Reconnecting'
}

/**
 * What a finished call spent at a model of its own, written as the terminal writes it.
 *
 * Empty for a call that asked none and for one the agent rounded to `0`: `0s at the model` answers
 * nothing.
 */
function waitedWord(waited: number | null): string {
  if (!waited) return ''
  const elapsed = waited < 60 ? `${waited}s` : `${Math.floor(waited / 60)}m ${String(waited % 60).padStart(2, '0')}s`
  return ` · ${elapsed} at the model`
}

/**
 * What the session is waiting on. A running hook wins over everything, since it holds the turn and
 * says what it is; a running check wins over the phase, which a check does not
 * change, and one function serves both places the word is drawn so they cannot disagree. A call
 * being written follows the check: the phase is the same for the whole wait, which can be minutes.
 */
export function workingWord(
  phase: Waiting | null,
  checking: Checking | null,
  composing: string | null = null,
  hook: Hook | null = null,
  retry: RetryDue | null = null,
  now: number = Date.now(),
): string {
  if (hook !== null) return `Running hook: ${hook.program} (${hook.moment})`
  if (checking !== null && 'file' in checking) return checking.file === 'pdf' ? 'Checking a PDF' : 'Checking a picture'
  if (checking !== null) return `Checking ${checking.lines} ${checking.lines === 1 ? 'line' : 'lines'}`
  if (composing !== null) return `Preparing a call: ${composing}`
  // A request waiting to be sent again says when, until the wait is over (VIEW-43).
  if (phase === 'reconnecting' && retry !== null) return reconnectingWords(retry, now) ?? phaseWord(phase)
  return phase ? phaseWord(phase) : 'Working'
}

/**
 * The line that says a turn is under way: what it is doing, for how long, and how much it has
 * written. Stopping it is the composer's Stop, which is where the eye already is while waiting;
 * a second Cancel here was one more thing to aim at for the same act.
 */
export function WorkingRow({ bot, word, tokens, turn, onAudit, thinking, showThinking, offerThinking, onThinking }: {
  /** The face of the bot answering, or `null` for a turn no bot answers. */
  bot: { avatar: string } | null
  /** The word for the time given, so a countdown ticks with the row's own clock (VIEW-43). */
  word: (now: number) => string
  tokens: number
  turn: number | null
  onAudit: OpenAudit
  thinking: string
  showThinking: boolean
  /** Whether the session has been sent any thinking, so that there is something to turn on. */
  offerThinking: boolean
  onThinking: (shown: boolean) => void
}): React.JSX.Element {
  const [since] = useState(() => Date.now())
  const [now, setNow] = useState(since)
  useEffect(() => {
    const tick = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(tick)
  }, [])
  const seconds = Math.floor((now - since) / 1000)
  const elapsed = seconds < 60 ? `${seconds}s` : `${Math.floor(seconds / 60)}m ${String(seconds % 60).padStart(2, '0')}s`
  return (
    <>
    <div className={`working${bot ? ' working-bot' : ''}`}>
      {/* For a bot, the bot itself, looking down at the page — the one place in the transcript
          its face carries something the header does not: it is *here*, at the point of
          attention, only while something is happening, and its posture is the indicator. It
          mounts already working, since the row exists only while a turn runs. A plain session
          has no face and keeps the spinner. */}
      {bot ? (
        <BotAvatar seed={bot.avatar} size={20} doing="working" />
      ) : (
        <ProgressRing mode="indeterminate" className="working-ring" data-test="working-ring" />
      )}
      <span className="working-word">{word(now)}…</span>
      <span className="count">
        {seconds > 0 && elapsed}
        {tokens > 0 && `${seconds > 0 ? ' · ' : ''}${tokens.toLocaleString()} tokens written`}
      </span>
      {/* Offered once the session has been sent thinking, and kept from then on rather than for the
          round that sent it, which would take it away before it could be pressed. A service that
          sends none never offers it. */}
      {offerThinking && <IconButton icon="idea" label="Thinking" tooltip={showThinking ? 'Hide thinking' : 'Show thinking'} size="tiny"
        className="thinking-toggle" pressed={showThinking} data-test="thinking-toggle" onClick={() => onThinking(!showThinking)} />}
      {turn !== null && <IconButton icon="shield-done" label="Audit" tooltip="Audit this turn" size="tiny" className="turn-audit-link"
        controls="turn-audit-inspector" onClick={(event) => onAudit(turn, event.currentTarget as HTMLButtonElement)} />}
    </div>
    {showThinking && <ThinkingTail text={thinking} />}
    </>
  )
}

/**
 * Consecutive tool calls, gathered into one run.
 *
 * A turn that reads five files and writes five more puts ten lines between the question
 * and the answer, and they are the least interesting thing on screen once it is over. A
 * run of them is one thing that happened, so it is drawn as one thing that can be put away.
 *
 * Only calls are gathered. A confirmation is waiting on an answer and confined content is
 * the point of the tool, so neither is ever swept into a fold with a lid on it.
 */
type Run = { kind: 'one'; entry: t.Entry } | { kind: 'run'; id: string; entries: t.Entry[] }

const isCall = (entry: t.Entry): boolean =>
  entry.kind === 'tool' || entry.kind === 'replayed-tool'

export function runs(entries: t.Entry[]): Run[] {
  const out: Run[] = []
  for (const entry of entries) {
    const last = out[out.length - 1]
    if (isCall(entry) && last?.kind === 'run') last.entries.push(entry)
    else if (isCall(entry)) out.push({ kind: 'run', id: entry.id, entries: [entry] })
    else out.push({ kind: 'one', entry })
  }
  // A run of one is just a line. Giving it a header and a chevron would be more furniture
  // than the thing it contains.
  return out.map((run) =>
    run.kind === 'run' && run.entries.length === 1 && run.entries[0]
      ? { kind: 'one', entry: run.entries[0] }
      : run,
  )
}

/**
 * Every entry, drawn. Memoised on its props, which are the entries and stable callbacks, so
 * nothing but a change to the conversation re-draws it.
 */
const EntryList = memo(function EntryList({
  entries, turns, running, focused, matched, marked,
  onTurnDisclosure, onAudit, onRecover, onChooseModel, onChooseAgent, onSettings, onDecide, onAnswer, onFork, rewind, onRewind,
  faces, botChat, cards, onOpenSummon,
}: {
  /** Each bot's name and face, by slug. */
  faces: Map<string, Face>
  /** Whether this is a bot's conversation, whose own replies carry no definition label (MEMORY-10). */
  botChat: boolean
  /** Where the "Replied to" cards go, in a bot's own conversation. */
  cards: Placement | null
  onOpenSummon: (summon: Summon) => void
  entries: t.Entry[]
  turns: Turns
  running: boolean
  focused: string | null
  matched: string | null
  marked: React.RefObject<HTMLDivElement | null>
  onTurnDisclosure: (turn: number, field: TurnDisclosure, open: boolean) => void
  onAudit: OpenAudit
  onRecover: () => void
  onChooseModel: () => void
  onChooseAgent: () => void
  onSettings: () => void
  onDecide: Answer
  onAnswer: AnswerQuestions
  onFork: (id: string) => void
  rewind: RewindPoint[]
  onRewind: (steps: number) => void
}): React.JSX.Element {
  const grouped = useMemo(() => runs(entries), [entries])
  // The current turn is everything after its `turn-start`; its runs are the ones still open.
  const current = useMemo(() => {
    if (!running) return null
    let from = entries.length - 1
    while (from >= 0 && entries[from]!.kind !== 'turn-start') from--
    return new Set(entries.slice(from + 1).map((entry) => entry.id))
  }, [entries, running])
  const lastReply = useMemo(() => [...entries].reverse().find((entry) => entry.kind === 'assistant')?.id, [entries])
  const undoing = useMemo(() => undoRow(entries, rewind), [entries, rewind])
  const undo = useMemo(() => rewind[0] && { running, onUndo: () => onRewind(rewind[0]!.steps) }, [rewind, running, onRewind])
  const answeredBy = useMemo(() => t.summonedReplies(entries), [entries])
  const addressedBy = useMemo(() => t.addressedReplies(entries, botChat), [entries, botChat])
  // The open-loops line a reply or error card ended its turn with, by that card's id. Drawn
  // between the card and its footer so the footer stays the turn's last row (OPEN-3).
  const loopsAfter = useMemo(() => {
    const after = new Map<string, t.Entry & { kind: 'open-loops' }>()
    entries.forEach((entry, at) => {
      const before = entries[at - 1]
      if (entry.kind === 'open-loops' && (before?.kind === 'assistant' || before?.kind === 'error')) after.set(before.id, entry)
    })
    return after
  }, [entries])
  const drawnUnder = useMemo(() => new Set([...loopsAfter.values()].map((entry) => entry.id)), [loopsAfter])
  return <>
    {grouped.map((run) => {
      const id = run.kind === 'run' ? run.id : run.entry.id
      const placed = cards?.before.get(id)
      const summoner = run.kind === 'one' ? answeredBy.get(run.entry.id) : undefined
      const addressee = run.kind === 'one' && summoner === undefined ? addressedBy.get(run.entry.id) : undefined
      if (drawnUnder.has(id)) return null
      const loops = run.kind === 'one' ? loopsAfter.get(run.entry.id) : undefined
      return <Fragment key={id}>
      {placed?.map((summon) => <RepliedCard key={`${summon.session.id}#${summon.prompt}`} summon={summon} faces={faces} onOpen={onOpenSummon} />)}
      {run.kind === 'run' ? (
        <ToolRun entries={run.entries} active={current?.has(run.id) ?? false} />
      ) : (
        // Wrapped only to catch the right-click. `display: contents` keeps the wrapper
        // out of the layout entirely, so the bubbles flow exactly as they did — the
        // alternative was an `onContextMenu` on each of the eleven shapes `Row` returns.
        <div
          data-entry-id={run.entry.id}
          className={`entry-hit${run.entry.id === focused || run.entry.id === matched ? ' focused' : ''}${run.entry.id === lastReply ? ' last-reply' : ''}`}
          ref={run.entry.id === focused ? marked : undefined}
          // A prompt is the one row that came from the person reading it, and the only one
          // a fork can be cut in front of, so it is a different kind of thing to
          // right-click. The menu it gets is still decided in the main process.
          onContextMenu={contextMenu(
            run.entry.kind !== 'user' ? 'entry'
              : pointForPrompt(rewind, run.entry.prompt) ? 'entry-user-rewindable' : 'entry-user',
            run.entry.id,
          )}
        >
          {summoner !== undefined && <SummonLabel slug={summoner} faces={faces} />}
          {addressee !== undefined && <AddressLabel name={addressee} />}
          {run.entry.kind === 'turn-start' ? <TurnNotices details={turns[run.entry.number]} onDisclosure={onTurnDisclosure} /> : <Row
            entry={run.entry}
            onRecover={onRecover}
            onChooseModel={onChooseModel}
            onChooseAgent={onChooseAgent}
            onSettings={onSettings}
            onDecide={onDecide}
            onAnswer={onAnswer}
            onFork={onFork}
            // Greyed rather than gone while a turn runs, the way the menu item is: a
            // control that disappears is one the reader has to go looking for again. Greyed
            // too for a prompt this window has sent and not yet been told the ordinal of:
            // that prompt is in the conversation, but nothing here knows where.
            forkable={!running && (run.entry.kind !== 'user' || run.entry.prompt !== undefined)}
            face={run.entry.kind === 'user' && run.entry.summoned !== undefined ? faces.get(run.entry.summoned) : undefined}
            revealed={run.entry.id === focused || run.entry.id === matched}
          />}
          {loops &&
            // Its own entry for search, focus and the context menu, inside the card's wrapper so
            // it sits between the card and the footer.
            <div
              data-entry-id={loops.id}
              className={`entry-hit${loops.id === focused || loops.id === matched ? ' focused' : ''}`}
              ref={loops.id === focused ? marked : undefined}
              onContextMenu={(event) => { event.stopPropagation(); contextMenu('entry', loops.id)(event) }}
            >
              <OpenLoopsLine text={loops.text} />
            </div>}
          {(run.entry.kind === 'assistant' || (run.entry.kind === 'error' && run.entry.turn !== undefined)) &&
            <TurnFooter details={run.entry.turn === undefined ? undefined : turns[run.entry.turn]} onAudit={onAudit}
              copy={run.entry.kind === 'assistant' ? run.entry.text : undefined}
              undo={run.entry.id === undoing ? undo : undefined} />}
        </div>
      )}
      </Fragment>
    })}
    {cards?.end.map((summon) => <RepliedCard key={`${summon.session.id}#${summon.prompt}`} summon={summon} faces={faces} onOpen={onOpenSummon} />)}
  </>
})

/**
 * A bot as the transcript draws it, from the bot rows. A bot deleted after it was summoned has no
 * row and so no `Face`; its label names it by slug with a generic icon.
 */
interface Face {
  name: string
  avatar: string
}

/** A bot's face and name in a Nala label. A bot since deleted is named by its slug, with no face. */
function BotLabel({ name, face, tooltip, test }: { name: string; face: Face | undefined; tooltip: string; test: string }): React.JSX.Element {
  return (
    <Label color="neutral" className="bot-label" data-test={test} data-tooltip={tooltip}>
      <span slot="icon-before" className="bot-label-face">
        {face ? <BotFace seed={face.avatar} size={16} /> : <Icon name="robot" />}
      </span>
      <span className="bot-label-name">{name}</span>
    </Label>
  )
}

/** The bot that answered, over its reply. */
function SummonLabel({ slug, faces }: { slug: string; faces: Map<string, Face> }): React.JSX.Element {
  const face = faces.get(slug)
  const name = face?.name ?? slug
  return (
    <div className="summon-label">
      <BotLabel name={name} face={face} tooltip={`Answered by ${name}`} test="summon-label" />
    </div>
  )
}

/**
 * An agent's name in a Nala label, with the agent mark the `@` list and the sidebar's Agents entry
 * give it, since an agent has no face.
 */
function AgentLabel({ name, tooltip, test }: { name: string; tooltip: string; test: string }): React.JSX.Element {
  return (
    <Label color="neutral" className="bot-label agent-label" data-test={test} data-tooltip={tooltip}>
      <span slot="icon-before" className="bot-label-face"><Icon name="robot" /></span>
      <span className="bot-label-name">{name}</span>
    </Label>
  )
}

/** The agent that answered, over its reply (ADDRESS-12), its icon on the reply's left text edge. */
function AddressLabel({ name }: { name: string }): React.JSX.Element {
  return (
    <div className="summon-label address-label">
      <AgentLabel name={name} tooltip={`Answered by ${name}`} test="address-label" />
    </div>
  )
}

/**
 * A message's words, with the marker of the bot it summoned drawn as that bot's label where the
 * person typed it. The marker is looked up by the name the bot has now, so a message that was
 * sent under another name is shown as typed.
 */
function SaidText({ text, summoned, face, addressed }: { text: string; summoned: string | undefined; face: Face | undefined; addressed?: string }): React.JSX.Element {
  // A prompt addressed to an agent is the task alone, as the bridge records it, so the agent it
  // was addressed to is drawn at its start where the person's marker stood.
  if (addressed !== undefined && summoned === undefined) {
    return <>
      <AgentLabel name={addressed} tooltip={`${addressed} answers this message`} test="address-mention" />
      {' '}{text}
    </>
  }
  const marker = summoned !== undefined && face ? summonMarker(face.name, summoned) : null
  const at = marker === null ? -1 : text.indexOf(marker)
  if (marker === null || at < 0 || !face) return <>{text}</>
  return <>
    {text.slice(0, at)}
    <BotLabel name={face.name} face={face} tooltip={`${face.name} answers this message`} test="summon-mention" />
    {text.slice(at + marker.length)}
  </>
}

/** How long a prompt can be before the rest sits behind Show more. */
const LONG_PROMPT_CHARS = 600
const LONG_PROMPT_LINES = 8

/**
 * The person's own words. A long paste folds so the reply stays on screen. Copy and Fork sit
 * outside the fold. Find opening this row expands it.
 */
function UserBubble({
  text,
  summoned,
  addressed,
  face,
  revealed,
  forkable,
  onCopy,
  onFork,
}: {
  text: string
  summoned: string | undefined
  addressed: string | undefined
  face: Face | undefined
  revealed: boolean
  forkable: boolean
  onCopy: () => string
  onFork: () => void
}): React.JSX.Element {
  const long = text.length > LONG_PROMPT_CHARS || text.split('\n').length > LONG_PROMPT_LINES
  const [open, setOpen] = useState(revealed)
  useEffect(() => { if (revealed) setOpen(true) }, [revealed])
  const expanded = !long || open
  return (
    <div className="bubble user">
      <div className={`bubble-text${expanded ? '' : ' folded'}`}>
        <SaidText text={text} summoned={summoned} face={face} addressed={addressed} />
      </div>
      {long && (
        <Button
          kind="plain-faint"
          size="tiny"
          className="prompt-more"
          aria-expanded={expanded}
          onClick={() => setOpen((shown) => !shown)}
        >
          {expanded ? 'Show less' : 'Show more'}
        </Button>
      )}
      {/* Inside the row rather than beside it. The wrapper this row sits in is
          `display: contents` and has no box to hang anything off, and the bubble is the
          only thing here that knows where the row actually is on screen. */}
      <div className="message-actions">
        <CopyButton text={onCopy} label="Copy message" />
        <Button
          kind="plain-faint"
          size="tiny"
          fab
          className="fork-here icon-button plain-faint tiny"
          aria-label="Fork from here"
          data-tooltip={
            forkable
              ? 'Fork from here · Start a session from what was said before this'
              : 'Wait for the turn to finish'
          }
          isDisabled={!forkable}
          onClick={onFork}
        >
          <span slot="icon-before"><ForkIcon /></span>
        </Button>
      </div>
    </div>
  )
}

/**
 * A reply this bot gave in another conversation, drawn in its own (MEMORY-14). Not an entry and
 * never part of what the bot is sent: it is drawn from the main process's record, and pressing it
 * opens the conversation the reply is in, at the prompt that summoned it.
 */
function RepliedCard({ summon, faces, onOpen }: { summon: Summon; faces: Map<string, Face>; onOpen: (summon: Summon) => void }): React.JSX.Element {
  const host = summon.host.kind === 'bot' ? faces.get(summon.host.slug) : undefined
  const where = summon.host.kind === 'bot' ? host?.name ?? summon.host.slug : projectLabel(summon.session.directory)
  return (
    <button type="button" className="replied-card" data-test="replied-card"
      data-tooltip={summon.host.kind === 'bot' ? `Open the conversation with ${where}` : `Open the chat in ${summon.session.directory}`}
      onClick={() => onOpen(summon)}>
      <span className="replied-head">
        <Icon name="message-bubble" />
        <span className="replied-to">Replied to</span>
        {summon.host.kind === 'bot'
          ? host ? <BotFace seed={host.avatar} size={16} /> : <Icon name="robot" />
          : <Icon name="folder-open" />}
        <span className="replied-where">{where}</span>
        <span className="replied-when num">{ago(Math.floor(summon.at / 1000))}</span>
      </span>
      <span className="replied-text">{summon.reply}</span>
    </button>
  )
}

const nothing = (): undefined => undefined
const NO_POINTS: RewindPoint[] = []
const NO_ENTRIES: t.Entry[] = []

/**
 * What a run did, in the agent's own verbs: "Read 3, Edit 1". Counted as sent rather than sorted
 * into kinds, because the verbs arrive in the reader's language and a list of English words to
 * match them against would miscount every other one.
 */
export function runSummary(entries: t.Entry[]): string {
  const counts = new Map<string, number>()
  for (const entry of entries) {
    const verb = entry.kind === 'tool' ? entry.activity.verb : entry.kind === 'replayed-tool' ? 'Replayed' : null
    if (verb) counts.set(verb, (counts.get(verb) ?? 0) + 1)
  }
  const verbs = [...counts].map(([verb, count]) => `${verb} ${count}`).join(', ')
  return verbs || `Worked through ${entries.length} step${entries.length === 1 ? '' : 's'}`
}

/**
 * A run of calls, folded under one line.
 *
 * Open while its turn is running, so the calls can be watched as they land, and folded when the
 * turn is over, when they are the least interesting thing between the question and the answer.
 * A saved conversation opens with every run folded for the same reason.
 */
const ToolRun = memo(function ToolRun({ entries, active }: { entries: t.Entry[]; active: boolean }): React.JSX.Element {
  const [open, setOpen] = useState(active)
  useEffect(() => { setOpen(active) }, [active])
  useEffect(() => {
    const reveal = (event: Event) => { if (entries.some((entry) => entry.id === (event as CustomEvent<string>).detail)) setOpen(true) }
    document.addEventListener('bravebot:reveal-entry', reveal)
    return () => document.removeEventListener('bravebot:reveal-entry', reveal)
  }, [entries])
  const working = active && entries.some((entry) => entry.kind === 'tool' && entry.activity.note === null)

  return (
    <section className={`tool-run ${open ? 'open' : ''}`}>
      <Collapse className="flat-collapse tool-run-collapse" isOpen={open} onToggle={({ open: next }) => setOpen(next)}
        title={runSummary(entries)} data-test="tool-run">
        <span slot="icon" className="tool-run-status" aria-hidden="true">
          {working ? <ProgressRing className="tool-ring" /> : <Icon name="window-console" />}
        </span>
        <div className="tool-run-lines">
          {entries.map((entry) => (
            <div key={entry.id} data-entry-id={entry.id}><Row
              key={entry.id}
              entry={entry}
              onDecide={nothing}
              onAnswer={nothing}
              // A run holds tool lines and nothing else, so neither of these can be reached
              // from in here — and a folded row carries no right-click either.
              onFork={nothing}
              forkable={false}
            /></div>
          ))}
        </div>
      </Collapse>
    </section>
  )
}, (before, after) => before.active === after.active && before.entries.length === after.entries.length
  && before.entries.every((entry, index) => entry === after.entries[index]))

/**
 * A series of questions the planner is putting to the person.
 *
 * The one question in the interface that is not a yes or a no, so it holds its own state
 * until it is sent. The questions are put one at a time with their position, and the answers
 * are sent in one reply once the last is settled, because the turn is blocked on the series
 * rather than on any one of them. Skipping a question moves on to the next, and the last one
 * ends the series however it was settled (ASK-6).
 *
 * A question with no rows is not a mistake — it can only be answered in the person's own
 * words — and every question keeps a free-text box for the same reason: the model's options
 * may all be wrong, and forcing a choice between them would put words in somebody's mouth.
 */
function Questions({
  request,
  answers,
  onAnswer,
}: {
  request: t.Entry & { kind: 'ask' }
  answers: AskAnswer[] | null
  onAnswer: AnswerQuestions
}): React.JSX.Element | null {
  const prompts = request.request.prompts
  const [step, setStep] = useState(() => asking.recall(request.id).step)
  const [chosen, setChosen] = useState(() => asking.recall(request.id).chosen)
  const [typed, setTyped] = useState(() => asking.recall(request.id).typed)
  const over = Boolean(answers) || Boolean(request.interrupted)
  useEffect(() => {
    if (over) asking.release(request.id)
    else asking.keep(request.id, { step, chosen, typed })
  }, [request.id, over, step, chosen, typed])
  // Next and Skip are pressed on the question they leave, and the button that was pressed is shut
  // by the time the next one is drawn, which drops focus on the page. Put it on the question that
  // took its place, so a person at the keyboard carries on from there.
  const card = useRef<HTMLDivElement>(null)
  const was = useRef(step.at)
  useEffect(() => {
    if (was.current === step.at) return
    was.current = step.at
    card.current?.querySelector<HTMLElement>('.choice, .typed')?.focus()
  }, [step.at])

  // Answered, or ended before it could be: either way the questions are a record rather than a
  // form, so they are drawn as text with no choices to press.
  if (over) {
    return (
      <div className="confirm ask">
        <CardHead icon="message-bubble" intent="Asked" subject={<span className="path">{prompts.length} question{prompts.length === 1 ? '' : 's'}</span>} />
        {prompts.map((prompt, at) => (
          // Keyed by position, not by `prompt.key`: that key is canonical *content*, and a
          // series may legitimately contain the same question twice. The order never
          // changes — the agent emits one prompt per question, in order — so the index is
          // both stable and unique where the content is only stable.
          <div className="asked-answer" key={at}>
            <div className="question">{prompt.question}</div>
            {answers && <div className="given"><Icon name="arrow-small-right" />{describe(prompt, answers[at])}</div>}
          </div>
        ))}
        {!answers && <Unanswered />}
      </div>
    )
  }

  const prompt = prompts[step.at]
  if (!prompt) return null
  const given = asking.answerOf(chosen, typed)
  // Nothing picked or typed is not an answer, and passing the question over is what Skip says.
  const blank = !given.typed && !given.chosen

  const choose = (index: number): void => {
    setChosen((old) => {
      if (!prompt.multiple) return old.includes(index) ? [] : [index]
      return old.includes(index) ? old.filter((one) => one !== index) : [...old, index].sort((a, b) => a - b)
    })
  }

  const settle = (answer: AskAnswer): void => {
    const next = asking.settle(step, answer, prompt.last)
    if ('answers' in next) {
      onAnswer(request.request.request, next.answers)
      return
    }
    setStep(next.step)
    setChosen([])
    setTyped('')
  }

  return (
    <div className="confirm ask" ref={card}>
      <CardHead icon="message-bubble" intent="Asked" subject={<span className="path">{prompt.place ?? '1 question'}</span>} />

      {/* Said again when the next question replaces this one, so a person using a screen reader
          learns that it did. */}
      <div aria-live="polite">
        <fieldset className="ask-question" key={step.at}>
          <legend>
            <span className="header">{prompt.header}</span>
            {prompt.multiple && <span className="any">pick any</span>}
          </legend>
          <div className="question">{prompt.question}</div>

          <ul className="choices">
            {prompt.rows.map((row) => {
              const on = chosen.includes(row.index)
              return (
                <li key={row.index}>
                  <button
                    className={`choice ${on ? 'picked' : ''}`}
                    aria-pressed={on}
                    onClick={() => choose(row.index)}
                  >
                    <Icon className="choice-mark" name={prompt.multiple ? (on ? 'checkbox-checked' : 'checkbox-unchecked') : (on ? 'radio-checked' : 'radio-unchecked')} />
                    <span className="choice-text">
                      <span className="label">{row.label}</span>
                      {row.detail && <span className="detail">{row.detail}</span>}
                    </span>
                  </button>
                </li>
              )
            })}
          </ul>

          <Input
            className="typed"
            size="small"
            value={typed}
            aria-label={`Your own answer to: ${prompt.question}`}
            placeholder={prompt.rows.length > 0 ? 'Or say something else…' : 'Your answer…'}
            onInput={({ value }) => setTyped(value)}
          />
        </fieldset>
      </div>

      <div className="confirm-actions">
        {/* Skipping is a real answer and the turn continues, so it is a button here rather than
            something a person has to leave blank and guess at. It moves on to the next question
            and leaves the rest of the series to be answered. */}
        <Button kind="plain-faint" size="small" className="reject" onClick={() => settle({})}>
          Skip
        </Button>
        <Button kind="filled" size="small" className="approve" isDisabled={blank} onClick={() => settle(given)}>
          {prompt.last ? 'Answer' : 'Next'}
        </Button>
      </div>
    </div>
  )
}

/**
 * What the window says about a session rather than in it, at the top of the conversation.
 *
 * Three notes, each one sentence and at most one link: that this session was cut out of another
 * (history, so it is the first thing in the transcript), that a kept yes about this directory is
 * why nothing asked (TRUST-23), and that auto-vetting was on when it opened (CHECK-11, which the
 * header chip keeps saying for as long as the session is open). A fourth, folded, lists what a
 * settings file wrote that is not in force, since its list can run long.
 *
 * None of them is a `t.Entry`, which is what keeps them out of `t.conversation` and therefore out
 * of every export: a note this window wrote about a session is not something the session said.
 * The fork link is a button and not a link, because nothing in this window navigates.
 */
export function SessionNotices({ forkedFrom, handedOffFrom = null, openLoops = null, kept, vetting, modeNotice, rules, refused = [], onOpenParent, onManage }: {
  forkedFrom: { title: string; prompt: number } | null
  /** The chat this one was started from with Hand Off to New Chat… (SESSION-34). */
  handedOffFrom?: { id: string; title: string } | null
  /** What a resumed session left open, as the bridge's translated sentence says it (OPEN-6). */
  openLoops?: string | null
  kept: KeptTrust | null
  vetting: boolean
  /** The notice of the mode a fresh session is in (MODE-5). */
  modeNotice?: t.Entry
  rules: SettingsRules | null
  /** The directories a settings file named that could not be opened, as the bridge's `foldersRefused` lists them. */
  refused?: RefusedFolder[]
  onOpenParent: () => void
  onManage: () => void
}): React.JSX.Element | null {
  const unheld = t.notInForce(rules, refused) || t.grantedRules(rules)
  // What a resumed session left open stays at the top of the scroll area, since the chat opens
  // at its end and the note is about where it stood (OPEN-6).
  const pinned = openLoops && (
    <div className="session-notices pinned">
      <p className="session-banner session-notice open-loops" role="note" data-test="open-loops">
        <Icon name="list-checks" />
        <span className="notice-text">{openLoops}</span>
      </p>
    </div>
  )
  if (!forkedFrom && !handedOffFrom && !kept && !vetting && !modeNotice && !unheld) return pinned || null
  return (<>
    {pinned}
    <div className="session-notices">
      {handedOffFrom && (
        <p className="session-banner session-notice" role="note" data-test="handed-off-from" data-tooltip={`Record ${handedOffFrom.id}`}>
          <Icon name="message-bubble" />
          <span className="notice-text">Handed off from <strong>{handedOffFrom.title}</strong>.</span>
        </p>
      )}
      {forkedFrom && (
        <p className="fork-banner session-notice divider">
          <span className="fork-mark"><ForkIcon /></span>
          <span className="notice-text">
            Forked from <strong>{forkedFrom.title}</strong>, before prompt {forkedFrom.prompt + 1}.
          </span>
          <Button kind="plain" size="tiny" className="link" onClick={onOpenParent} data-tooltip="Show the chat this was forked from">
            View original
          </Button>
        </p>
      )}
      {kept && (
        <p className="session-banner session-notice" role="note" data-tooltip={`Trusted ${ago(kept.at)} · kept in ${kept.shownPath}`}>
          <Icon name="shield-done" />
          <span className="notice-text">You trusted this directory, so chats started here are not asked.</span>
          <Button kind="plain" size="tiny" className="link" onClick={onManage}>Manage</Button>
        </p>
      )}
      {vetting && (
        <p className="session-banner session-notice" role="note">
          <Icon name="shield-done" />
          <span className="notice-text">
            Auto-vetting is on. A check that finds nothing reads content to the model without asking you.
            Kept in <code>~/.bravebot/vetting</code>.
          </span>
        </p>
      )}
      {modeNotice?.kind === 'narration' && <ModeNotice text={modeNotice.text} id={modeNotice.id} />}
      {unheld && rules && <RulesBanner rules={rules} refused={refused} />}
    </div>
  </>)
}

/**
 * What a settings file wrote that is not in force in this conversation.
 *
 * Drawn only where there is something to say. A rule that reads as protection and is not in
 * force is worth telling the person about, and so is an allow rule that will not stop a question
 * it was written to stop. The checkout rules a yes granted are said too, and where the grant is
 * kept, since they now answer questions; a granted rule is never listed as not in force, because
 * the bridge lists it under `granted` and not under `proposed`.
 */
export function RulesBanner({ rules, refused: folders = [] }: { rules: SettingsRules; refused?: RefusedFolder[] }): React.JSX.Element {
  const refused = t.refusedPaths(rules)
  const ignored = rules.filesystemIgnored ?? []
  const granted = rules.granted ?? []
  const { closed, refused: unlisted } = unopened(rules, folders)
  const dropped = rules.droppedKeys ?? []
  const count = rules.unreadable.length + rules.proposed.length + closed.length + unlisted.length + refused.length + ignored.length + dropped.length + (rules.namedWithheld ? 1 : 0)
  return (
    <details className="rules-banner" role="note" data-test="rules-note">
      <summary className="session-notice">
        <Icon name={count > 0 ? 'warning-triangle-outline' : 'shield-done'} />
        <span className="notice-text">
          {count > 0 && (
            <strong>
              {count} permission {count === 1 ? 'setting is' : 'settings are'} not in force.
            </strong>
          )}
          {count > 0 && granted.length > 0 && ' '}
          {granted.length > 0 && (count > 0 ? words.uiRulesNoteGrantedSummary({ count: granted.length }) : <strong>{words.uiRulesNoteGrantedSummary({ count: granted.length })}</strong>)}
          {' '}Details
        </span>
      </summary>
      {granted.length > 0 && (
        <div data-test="rules-note-granted">
          <p>{words.uiRulesNoteGranted()}</p>
          <ul>
            {granted.map((entry, index) => (
              <li key={index}>
                <code>{entry.shownRule}</code> from <code>{entry.shownFile}</code>
                {entry.before && <> ({words.uiRulesNoteGrantedBefore()})</>}
              </li>
            ))}
          </ul>
          <p>
            {rules.shownGrantedRecord
              ? words.uiRulesNoteGrantedRecord({ path: rules.shownGrantedRecord })
              : words.uiRulesNoteGrantedThisChat()}
          </p>
        </div>
      )}
      {rules.namedWithheld && <p>{rules.namedWithheld}</p>}
      {dropped.length > 0 && (
        <>
          <p>{words.uiRulesNoteDropped()}</p>
          <ul data-test="rules-note-dropped">
            {dropped.map((said, index) => (
              <li key={index}>{said}</li>
            ))}
          </ul>
        </>
      )}
      {rules.unreadable.length > 0 && (
        <>
          <p>These entries could not be read as rules, so they decide nothing:</p>
          <ul>
            {rules.unreadable.map((entry, index) => (
              <li key={index}>{entry.said}</li>
            ))}
          </ul>
        </>
      )}
      {rules.proposed.length > 0 && (
        <>
          <p>{words.uiRulesNoteProposed()}</p>
          <ul data-test="rules-note-proposed">
            {rules.proposed.map((entry, index) => (
              <li key={index}>
                <code>{entry.shownRule}</code> from <code>{entry.shownFile}</code>
              </li>
            ))}
          </ul>
        </>
      )}
      {closed.length > 0 && (
        <>
          <p>{words.uiRulesNoteDirectories()}</p>
          <ul data-test="rules-note-directories">
            {closed.map((directory, index) => (
              <li key={index}>
                <code>{directory.shown}</code>{directory.problem && <>: {directory.problem}</>}
              </li>
            ))}
          </ul>
        </>
      )}
      {unlisted.length > 0 && (
        <>
          <p>{words.uiRulesNoteRefused()}</p>
          <ul data-test="rules-note-refused">
            {unlisted.map((folder, index) => (
              <li key={index}>
                <code>{folder.shownDirectory}</code>: {folder.shownProblem}
              </li>
            ))}
          </ul>
        </>
      )}
      {refused.length > 0 && (
        <>
          <p>
            These paths for the programs the agent runs are not in force. A program that
            would have been held back by a refused one is not started:
          </p>
          <ul>
            {refused.map((entry, index) => (
              <li key={index}>
                <code>{entry.key}</code> <code>{entry.shownPath ?? entry.path}</code>: {entry.refused}
              </li>
            ))}
          </ul>
        </>
      )}
      {ignored.length > 0 && (
        <>
          <p>A project’s settings file can refuse a path to a program and never add one, so these are not obeyed:</p>
          <ul>
            {ignored.map((entry, index) => (
              <li key={index}>
                <code>{entry.key}</code> in <code>{entry.shownFile ?? entry.file}</code>
              </li>
            ))}
          </ul>
        </>
      )}
    </details>
  )
}

/**
 * Where the controls were on a question the turn ended before anybody answered.
 *
 * The same slot as the `decided` line, because it is the same kind of statement: what became of
 * this question. There is nothing to press because the channel that would have carried the
 * answer is gone, and a button that silently did nothing would be worse than none.
 */
function Unanswered(): React.JSX.Element {
  return <div className="decided unanswered">Nobody answered this</div>
}

/**
 * The two answers on a yes-or-no card. The words are the card's own. `kind` chooses the method
 * the answer is sent through, and the agent checks that against the question actually waiting.
 */
function YesOrNo({
  kind,
  request,
  onDecide,
  reject,
  approve,
}: {
  kind: t.Asked
  request: number
  onDecide: Answer
  reject: string
  approve: string
}): React.JSX.Element {
  return (
    <>
      <Button kind="plain-faint" size="small" className="reject" onClick={() => onDecide(kind, request, false)}>
        {reject}
      </Button>
      <Approve onClick={() => onDecide(kind, request, true)}>
        {approve}
      </Approve>
    </>
  )
}

/**
 * A fetch's answers where the card may keep the host for the chat (FETCH-3): no, this page, and
 * this site for the rest of the chat. The third is its own button, outlined as a standing answer
 * is, because it answers fetches not yet asked.
 */
export function FetchAnswers({
  request,
  host,
  onDecide,
}: {
  request: number
  host: string
  onDecide: Answer
}): React.JSX.Element {
  return (
    <>
      <Button kind="plain-faint" size="small" className="reject" onClick={() => onDecide('fetch', request, false)}>
        Don’t fetch
      </Button>
      <Approve kind="outline" className="approve always" standing tooltip={`Fetch any page of ${host} without asking for the rest of this chat`} onClick={() => onDecide('fetch', request, true, true)}>
        Fetch from this site for this chat
      </Approve>
      <Approve onClick={() => onDecide('fetch', request, true)}>
        Fetch once
      </Approve>
    </>
  )
}

/**
 * The answers to a question with a standing third one: no, yes, and yes without asking again.
 *
 * The standing answer is its own button rather than a checkbox beside yes, as on a run, because
 * it answers questions not yet asked and should take its own deliberate press. `always` is null
 * where it cannot be given.
 */
function ThreeAnswers({
  kind,
  request,
  onDecide,
  reject,
  approve,
  always,
  alwaysTooltip,
}: {
  kind: t.Asked
  request: number
  onDecide: Answer
  reject: string
  approve: string
  always: string | null
  alwaysTooltip: string
}): React.JSX.Element {
  return (
    <>
      <NotedReject kind={kind} request={request} onDecide={onDecide}>
        {reject}
      </NotedReject>
      {always && (
        <Approve kind="outline" className="approve always" standing tooltip={alwaysTooltip} onClick={() => onDecide(kind, request, true, true)}>
          {always}
        </Approve>
      )}
      <NotedApprove kind={kind} request={request} onDecide={onDecide}>
        {approve}
      </NotedApprove>
    </>
  )
}

/**
 * The plain no, sent with the note typed in its answers row (PROMPT-12). Outside a noting row
 * there is no note and it answers as a bare no.
 */
export function NotedReject({ kind, request, onDecide, children }: {
  kind: t.Asked
  request: number
  onDecide: Answer
  children: React.ReactNode
}): React.JSX.Element {
  const note = useNote()
  return (
    <Button kind="plain-faint" size="small" className="reject"
      onClick={() => note ? onDecide(kind, request, false, false, note) : onDecide(kind, request, false)}>
      {children}
    </Button>
  )
}

/** The plain yes, sent with the note typed in its answers row (PROMPT-12). It waits as `Approve` does. */
export function NotedApprove({ kind, request, onDecide, children }: {
  kind: t.Asked
  request: number
  onDecide: Answer
  children: React.ReactNode
}): React.JSX.Element {
  const note = useNote()
  return (
    <Approve onClick={() => note ? onDecide(kind, request, true, false, note) : onDecide(kind, request, true)}>
      {children}
    </Approve>
  )
}

/** A fold's title on a stopped run, with the carat a card's Details fold has. */
function PlanSummary({ children }: { children: React.ReactNode }): React.JSX.Element {
  return <summary><Icon className="chevron" name="carat-right" />{children}</summary>
}

/**
 * A manifest run that stopped, with what it produced.
 *
 * A declined plan is one caption line, since the decided card above it shows the plan. Otherwise
 * three cases read differently. The person stopped it, the agent refused or failed it and said
 * why, or the model service failed. The plan and the steps that ran are shown in every case
 * where they exist, because the run somebody needs to read is the one that stopped.
 */
function PlanEnded({ ended }: { ended: ManifestError }): React.JSX.Element {
  // The decided card above already shows the declined plan, so the ending is one caption line.
  if (ended.declined === true && !ended.stopped) {
    return (
      <p className="session-notice plan-ended-note">
        <span className="notice-text">
          Nothing was read or written.
          {ended.record && <> Saved as run <code>{ended.record}</code>.</>}
        </span>
      </p>
    )
  }
  const title = ended.stopped
    ? 'You stopped this run'
    : ended.problem
      ? 'The run stopped'
      : failureSummary(ended.category ?? ended.kind, null, ended.accountMessage, ended.failureMessage, ended.failureCause).title
  const detail: React.ReactNode = ended.stopped
    ? 'Steps that finished before the stop remain in the project. The run was not saved.'
    : ended.problem ?? (ended.accountMessage
      ? <FailureSentence text={ended.accountMessage} command={ended.accountCommand} />
      : ended.failureMessage
        ? <FailureSentence text={ended.failureMessage} codes={ended.failureCodes} />
        : failureSummary(ended.category ?? ended.kind).description)
  const attempt = ended.attempt
  return (
    <div className={`plan-ended ${ended.stopped ? 'quiet' : 'failed'}`}>
      <strong>{title}</strong>
      <p className="plan-detail">{detail}</p>
      {attempt?.plan && (
        <details>
          <PlanSummary>The plan</PlanSummary>
          <pre className="plan-text">{attempt.plan}</pre>
        </details>
      )}
      {!attempt?.plan && attempt?.proposed && (
        <details>
          <PlanSummary>What the planner proposed, which could not be used</PlanSummary>
          <pre className="plan-text">{attempt.proposed}</pre>
        </details>
      )}
      {!!attempt?.steps.length && (
        <details open>
          <PlanSummary>Steps that ran</PlanSummary>
          <pre className="plan-text">{attempt.steps.join('\n')}</pre>
        </details>
      )}
      {ended.record && <p className="plan-record">Saved as run <code>{ended.record}</code>.</p>}
    </div>
  )
}

/**
 * What a request reaches that nothing in the agent holds, where it reaches anything.
 *
 * Drawn by every card whose request can spend such access, in the same words, so that a
 * metadata service reached by a command and one reached by a fetch read as the same grant.
 * Nothing is drawn for a request that reaches none, which is nearly every one.
 */
function AmbientNotice({ ambient, deciding = false }: { ambient?: Ambient[]; deciding?: boolean }): React.JSX.Element | null {
  if (!ambient?.length) return null
  const notice = (
    <Alert type="warning" size="small" className="card-alert warn">
      <Icon name="shield-alert" slot="icon" />
      This spends access that is yours elsewhere. Nobody is asked for it at the moment it
      is used, and nothing here takes it back afterwards.
      <ul>
        {ambient.map((spent) => (
          <li key={`${spent.authority}:${spent.named}`}>
            <code>{spent.named}</code>: {t.ambientSentence(spent.authority)}
          </li>
        ))}
      </ul>
    </Alert>
  )
  return deciding ? <div data-deciding="all">{notice}</div> : notice
}

/** What somebody answered, in words, for the record left in the transcript. */
function describe(prompt: AskPrompt, answer: AskAnswer | undefined): string {
  if (!answer) return 'Declined'
  if (answer.typed) return answer.typed
  const chosen = answer.chosen ?? []
  if (chosen.length === 0) return 'Declined'
  return chosen
    .map((index) => prompt.rows.find((row) => row.index === index)?.label ?? `#${index}`)
    .join(', ')
}

type RowProps = {
  entry: t.Entry
  onRecover?: () => void
  onChooseModel?: () => void
  onChooseAgent?: () => void
  onSettings?: () => void
  onDecide: Answer
  onAnswer: AnswerQuestions
  onFork: (id: string) => void
  /** Whether a fork can be taken at all right now: false while a turn is running. */
  forkable: boolean
  /** The bot a prompt summoned, for its label in the message. */
  face?: Face
  /** Open a long prompt: find or a fork landing landed on this row. */
  revealed?: boolean
  /**
   * What an entry the person can no longer answer says became of it, in place of "Request cancelled
   * when the turn ended". A window that shares a session with another client uses it for a question
   * that was settled without telling it who answered or how.
   */
  interruptedNote?: string
}

/**
 * One transcript entry, drawn.
 *
 * Exported because this is where the marking rule lands: which entries are formatted and which
 * are shown inside a container of their own is decided here rather than in the components below,
 * so `scripts/marking.test.mjs` renders this to assert it.
 */
/** The bridge's sentence about the mode just entered (MODE-5), drawn as the notes about a session are. */
/** `id` is the entry's where the notice stands over a fresh session's composer, so Find can jump to it there. */
function ModeNotice({ text, id }: { text: string; id?: string }): React.JSX.Element {
  return (
    <p className="session-notice mode-notice" role="note" data-test="mode-notice" data-entry-id={id}>
      <Icon name="warning-triangle-outline" />
      <span className="notice-text">{text}</span>
    </p>
  )
}

/** The bridge's open-loops line (OPEN-3) as a narration row, drawn as sent: nothing here reads its words. */
function OpenLoopsLine({ text }: { text: string }): React.JSX.Element {
  return <div className="open-loops" data-test="open-loops"><Icon name="list-checks" /><span>{text}</span></div>
}

export const Row = memo(function Row({
  entry,
  onRecover,
  onChooseModel,
  onChooseAgent,
  onSettings,
  onDecide,
  onAnswer,
  onFork,
  forkable,
  face,
  revealed,
  interruptedNote,
}: RowProps): React.JSX.Element {
  const card = (
    <Card
      entry={entry}
      onRecover={onRecover}
      onChooseModel={onChooseModel}
      onChooseAgent={onChooseAgent}
      onSettings={onSettings}
      onDecide={onDecide}
      onAnswer={onAnswer}
      onFork={onFork}
      forkable={forkable}
      face={face}
      revealed={revealed}
    />
  )
  if (!entry.interrupted) return card
  // A question the turn ended before anybody answered. It keeps the card it was, with its head,
  // its label, its reach and its warnings, inside a fold saying what became of it. Summarising
  // the entry into a bare `<pre>` instead is the cheap thing to draw and releases the bytes with
  // none of the marking LAYER-5 owes them: no container of their own, no origin, no label, no
  // reach line, and for an untrusted write neither the border nor the sentence saying nobody
  // vouched for it. The turn ending declassifies nothing.
  return (
    <div className="interrupted-request">
      <strong>{interruptedNote ?? 'Request cancelled when the turn ended'}</strong>
      <Collapse title="Request details" isOpen={undefined} data-test="interrupted-details">
        {card}
      </Collapse>
    </div>
  )
})

/** The bridge's note about the agent the chat runs under, a warning where that agent is gone. Plain text. */
function AgentNote({ text, gone }: { text: string; gone: boolean }): React.JSX.Element {
  return (
    <div className={gone ? 'narration agent-note gone' : 'narration agent-note'} data-test="agent-note">
      <Icon name={gone ? 'warning-triangle-outline' : 'robot'} /><span>{text}</span>
    </div>
  )
}

/**
 * The card itself, which is the same card whether or not the turn it belongs to ended.
 *
 * What ending it changes is only whether the question can still be answered: `answerable` is
 * false for an interrupted entry, and every arm that would draw controls draws
 * `<Unanswered />` instead. Nothing about how the content is marked depends on it.
 */
function Card({
  entry,
  onRecover,
  onChooseModel,
  onChooseAgent,
  onSettings,
  onDecide,
  onAnswer,
  onFork,
  forkable,
  face,
  revealed,
}: RowProps): React.JSX.Element {
  const answerable = entry.interrupted !== true
  if (entry.kind === 'narration' && entry.agent) return <AgentNote text={entry.text} gone={entry.agent === 'gone'} />
  switch (entry.kind) {
    case 'turn-start': return <></>
    case 'user':
      return (
        <UserBubble
          text={entry.text}
          summoned={entry.summoned}
          addressed={entry.addressed}
          face={face}
          revealed={revealed === true}
          forkable={forkable}
          onCopy={() => entry.text}
          onFork={() => onFork(entry.id)}
        />
      )

    case 'assistant':
      // The only formatted surface in the app. See Markdown.tsx for why it is the only one.
      return (
        <div className="bubble assistant">
          <Markdown text={entry.text} />
        </div>
      )

    case 'open-loops':
      return <OpenLoopsLine text={entry.text} />

    case 'narration':
      if (entry.modeNotice) return <ModeNotice text={entry.text} />
      return <div className={entry.refused ? 'narration refused' : 'narration'}><Icon name={entry.refused ? 'warning-triangle-outline' : 'file-text'} /><span><FailureSentence text={entry.text} command={entry.command} /></span></div>

    case 'ask-settled':
      // The kernel's words for each question and what became of it, in the register of the other
      // lines that say what happened on the way to a reply. Drawn as text, so a question or an
      // answer that looks like markup or a command is shown as typed.
      return (
        <div className="attached ask-settled">
          <Icon name="file-text" />
          <ul>
            {entry.rows.map((row, at) => (
              <li key={at}><span>{row.question}</span><span className="ask-settled-outcome">{row.outcome}</span></li>
            ))}
          </ul>
        </div>
      )

    case 'attached':
      // A line rather than a bubble, and the path rather than the contents. This is the same
      // register the tool lines are in — something that happened on the way to the reply — which
      // is what it is: a file somebody named, read at the top of a turn.
      return (
        <div className="attached" data-tooltip={entry.path}>
          <Icon name="file-text" />Read {entry.path}
        </div>
      )

    case 'consolidation':
      // The same line register as the attachment above, and deliberately not a bubble. This is
      // something that happened on the way to a reply rather than something anybody said, and the
      // whole reason it has an entry of its own is that drawing it as a prompt would claim
      // otherwise. Reached only from the record's own tag, never from a message's wording, so
      // nothing anybody types earns this row.
      return <div className="attached consolidation"><Icon name="refresh" />Asked to bring its memory up to date</div>

    case 'session-message':
      // Drawn from the record's fields and never from a prompt's wording, so nothing anybody types
      // earns this row. The words are quoted, and are the sender's where the message came in.
      return (
        <div className="session-message">
          <strong>{entry.heading}</strong>
          {entry.text === null
            ? <span>{entry.kept}</span>
            : <blockquote>{entry.text}</blockquote>}
        </div>
      )

    case 'watch':
      return <div className="watch-turn"><Icon name="eye-on" /><strong>{entry.text}</strong><span>Automatic turn · file contents still follow normal read permissions</span></div>
    case 'goal-turn':
      // The prompt of a turn the goal started, which the person did not type: a line in the
      // register of a watch's turn rather than their bubble. Reached only from `goal.carried`. The
      // head is one line, and the sentence it sent waits under a collapsed Details, as on a card.
      return (
        <div className="watch-turn goal-turn" data-test="goal-turn">
          <Icon name="flag" /><strong>Goal not met yet, so the work carries on</strong><span>Automatic turn · sent by /goal</span>
          <div className="goal-turn-details">
            <Collapse className="card-details" title="Details" isOpen={undefined}>
              <p className="goal-turn-prompt">{entry.text}</p>
            </Collapse>
          </div>
        </div>
      )
    case 'goal-notice':
      return (
        <div className={`goal-notice ${entry.tone}`} data-test="goal-notice">
          <Icon name={GOAL_ICONS[entry.tone]} />
          <div className="goal-notice-lines">
            {entry.text.split('\n').map((line, at) => <div key={at}><GoalSentence text={line} /></div>)}
          </div>
        </div>
      )
    case 'loop-tick':
      // The line the tick sends, cut to one line with the whole of it in the tooltip, then how
      // many ticks in a row found nothing.
      return (
        <div className="watch-turn loop-turn" data-test="loop-tick">
          <Icon name="clock" />
          <strong>{entry.head}</strong>
          <span aria-hidden="true">·</span>
          <span className="loop-turn-prompt" data-tooltip={entry.line}>{entry.line}</span>
          {entry.quiet && <span className="loop-turn-quiet">· {entry.quiet}</span>}
        </div>
      )
    case 'error':
      return <ErrorCard category={entry.category} accountMessage={entry.accountMessage} accountCommand={entry.accountCommand} failureMessage={entry.failureMessage} failureCodes={entry.failureCodes} failureCause={entry.failureCause} attempts={entry.attempts} status={entry.status} cutOff={entry.cutOff} detail={entry.text} onRetry={onRecover} onModel={onChooseModel} onAgent={onChooseAgent} onSettings={onSettings} />

    case 'voice-line':
      // A line of a voice call the record kept, which is data the provider produced and never a
      // prompt the person typed: drawn as plain text in a row of its own, so nothing a call said
      // earns the look of the interface's own rows or of a typed turn.
      return (
        <div className={`voice-line ${entry.role}`} data-test="voice-line">
          {entry.role === 'user' || entry.role === 'assistant'
            ? <><strong>{entry.role === 'user' ? 'You (voice)' : 'Assistant (voice)'}</strong>: <span>{entry.text}</span></>
            : <em>{entry.text}</em>}
        </div>
      )

    case 'replayed-tool':
      // No outcome, because the record does not keep one. Drawn quietly for the same
      // reason: a call the agent could not even name reads as "Tool", and giving that
      // the prominence of a real line would be worse than the gap.
      return (
        <div className="tool replayed">
          <span className="tool-status" aria-hidden="true"><Icon name="check-normal" /></span>
          <span className="tool-body">
            <span className="call"><span className="verb">{entry.text}</span></span>
            {entry.why && <span className="why" data-tooltip={entry.why.length > WHY_WIDTH ? entry.why : undefined}>{entry.why}</span>}
          </span>
        </div>
      )

    case 'tool': {
      const { activity, landing } = entry
      const running = activity.note === null
      return (
        <div className={`tool ${activity.failed ? 'failed' : ''} ${running ? 'running' : ''}`}>
          <span className="tool-status" role="img" aria-label={running ? 'Running' : activity.failed ? 'Failed' : 'Done'}>
            {running ? <ProgressRing className="tool-ring" /> : <Icon name={activity.failed ? 'close' : 'check-normal'} />}
          </span>
          <span className="tool-body">
            <span className="call">
              <span className="verb">{activity.verb}</span>
              {activity.shownTarget && <span className="target" data-tooltip={activity.shownTarget.length > TARGET_WIDTH ? activity.shownTarget : undefined}>{middleTruncate(activity.shownTarget, TARGET_WIDTH)}</span>}
            </span>
            {activity.why && <span className="why" data-tooltip={activity.why.length > WHY_WIDTH ? activity.why : undefined}>{activity.why}</span>}
          </span>
          {!running && (
            <span className="note">
              {activity.note}
              {waitedWord(activity.waitedSeconds)}
            </span>
          )}
          {landing && isConfined(landing) && (
            <Label mode="outline" color="blue" className="confined" data-tooltip={landingHint(landing)}>
              {landing === 'quarantined' ? 'quarantined' : 'name only'}
            </Label>
          )}
        </div>
      )
    }

    case 'quarantined': {
      const { shown } = entry
      return (
        <div className="quarantine">
          <div className="quarantine-head">
            <Icon name="shield-done" className="card-kind" />
            <span className="mark">confined</span>
            {/* Ellipsised, and it is a path: what gets cut is the part that identifies it. */}
            <span className="origin" data-tooltip={shown.origin}>
              {shown.origin}
            </span>
            {shown.reach === 'no_model' && <span className="reach">in no model’s context</span>}
            <LabelChip label={shown.labelAxes} />
          </div>
          <pre className="preview">{shown.preview.join('\n')}</pre>
          <div className="quarantine-foot">
            {shown.lines} line{shown.lines === 1 ? '' : 's'} total
            {shown.reach === 'no_model' && (
              <Collapse className="card-details" title="Details" isOpen={undefined}>
                Nothing can be sent to read this. Only its line count and origin are known to the conversation.
              </Collapse>
            )}
          </div>
        </div>
      )
    }

    case 'confirm': {
      const { request, decision } = entry
      const stats = t.diffStats(request.changes)
      return (
        <DecisionCard
          className={`confirm ${request.untrusted ? 'untrusted' : ''}`}
          answerable={answerable}
          subject={request.shownPath}
          decided={decision === null ? null : {
            tone: decision,
            text: request.intent === 'remove'
              ? (decision === 'approve' ? 'You approved this deletion' : 'You kept this file')
              : (decision === 'approve' ? 'You approved this write' : 'You refused this write'),
            note: entry.note,
          }}
          head={<CardHead icon="edit-box" intent={INTENT_WORD[request.intent]} deciding
            subject={<code className="path" data-tooltip={request.shownPath}>{request.shownPath}</code>}
            counts={<span className="counts" aria-label={`${stats.added} added, ${stats.removed} removed`}><span className="stat added">+{stats.added}</span><span className="stat removed">−{stats.removed}</span></span>}
            trust={request.untrusted && <Label mode="loud" color="yellow" className="trust-label"><Icon name="warning-triangle-filled" slot="icon-before" />Untrusted source</Label>} />}
          noting={{ refusal: request.intent === 'remove' ? 'Keep the file' : 'Don’t write', refuse: (note) => onDecide('confirm', request.request, false, false, note) }}
          actions={<>
            <NotedReject kind="confirm" request={request.request} onDecide={onDecide}>
              {request.intent === 'remove' ? 'Keep the file' : 'Don’t write'}
            </NotedReject>
            <NotedApprove kind="confirm" request={request.request} onDecide={onDecide}>
              {request.intent === 'remove' ? 'Delete this file' : request.existing ? 'Apply this change' : 'Create this file'}
            </NotedApprove>
          </>}
        >
          {/* The request the answer sends out, above everything about the file: the person answers for it. */}
          {request.outgoing && <div className="processor-remark" data-test="outgoing-request" data-deciding="all"><strong>{request.outgoing.heading}</strong>
            <pre>{request.outgoing.text}</pre>
            <small>{request.outgoing.attribution}</small>
          </div>}
          {request.untrusted && (
            <p className="warn" data-deciding="all">
              <Icon name="warning-triangle-filled" />
              <span>This came from somewhere nobody vouched for. The agent never read it — an
              isolated processor wrote it. Read it as you would a stranger’s patch.</span>
            </p>
          )}
          {!request.exact && (
            <p className="warn" data-deciding="all">
              <Icon name="warning-triangle-filled" />
              <span>The files were too dissimilar to diff exactly. This is an approximation of
              the change.</span>
            </p>
          )}
          {request.writtenSinceCheckout && (
            <p className="warn" data-deciding="all">
              <Icon name="warning-triangle-filled" />
              <span>This session wrote to this file in the working directory after the checkout was
              made, so it may hold changes the checkout’s copy does not. Read the difference before
              approving.</span>
            </p>
          )}
          {request.lineEndings && <p className="permission-scope" data-test="line-endings" data-deciding="all">{request.lineEndings}</p>}
          <HiddenCharacters note={request.hiddenNote} />
          {request.credentials && request.credentials.length > 0 && <Alert type="warning" size="small" className="card-alert credential-finding">
            <Icon name="shield-alert" slot="icon" />
            <span slot="title" data-deciding="all">This looks like it would put a secret in the tree</span>
            <ul data-deciding="all">{request.credentials.map((found) => <li key={found}>{found}</li>)}</ul>
            <small>Going by the name beside the value and how the value reads. Nothing recognised it as a particular provider’s key, so it is a guess and yours to settle.</small>
          </Alert>}
          {/* Outside the fold and above the diff, as the terminal draws it: the answer waits on it. */}
          {request.remark && <div className="processor-remark" data-deciding="all"><strong>Processor’s remark · untrusted</strong>
            <pre>{request.remark.preview.join('\n')}</pre>
            <small><LabelChip label={request.remark.labelAxes} />{request.remark.lines > request.remark.preview.length ? `${request.remark.lines - request.remark.preview.length} more lines not shown. ` : ''}Review the diff before approving.</small>
          </div>}
          <Diff changes={request.changes} path={request.path} shownPath={request.shownPath} untrusted={request.untrusted} deciding />
        </DecisionCard>
      )
    }

    case 'run': {
      const { request, decision, remember } = entry
      const commands = request.stages.length
      const lent = request.requestedScopes ?? []
      return (
        <DecisionCard
          className={`confirm run ${request.releasesPrivate ? 'releases' : ''} ${request.unconfined ? 'unconfined' : ''}`}
          answerable={answerable}
          subject={request.stages.map((stage) => stage.display).join(' | ')}
          decided={decision === null ? null : {
            tone: decision,
            text: decision === 'reject' ? 'You refused this command' : remember ? 'You ran this and vouched for the programs' : 'You ran this once',
            note: entry.note,
          }}
          head={<CardHead icon="window-console" intent={commands === 1 ? 'Run a command' : `Run ${commands} commands`} deciding
            subject={<code className="path" data-tooltip={request.shownDirectory}>{request.shownDirectory}</code>} />}
          noting={{ refusal: 'Don’t run', standing: request.canBeRemembered, refuse: (note) => onDecide('run', request.request, false, false, note) }}
          actions={<>
            <NotedReject kind="run" request={request.request} onDecide={onDecide}>
              Don’t run
            </NotedReject>
            {/* Separate from "Run once" rather than a checkbox beside it: remembering
                answers every later question about these programs, so it should take its
                own deliberate press. The tooltip says exactly what it would cover. */}
            {request.canBeRemembered && (
              <Approve
                kind="outline" className="approve always" standing
                tooltip={`Stop asking about: ${request.vouches.map((v) => v.display).join(', ')}. Revoke through Permissions.`}
                onClick={() => onDecide('run', request.request, true, true)}
              >
                Trust command and output
              </Approve>
            )}
            <NotedApprove kind="run" request={request.request} onDecide={onDecide}>
              Run once
            </NotedApprove>
          </>}
        >
          {/* The line the planner wrote, above the plan and as context. It is not what the
              answer binds to: two spellings that compile alike are one thing to agree to, and
              the plan below is the one being agreed to. Drawn all the same, because a reader
              comparing the two is what would catch a compiler that got the line wrong. */}
          {request.line && <p className="permission-scope" data-deciding="all"><strong>The model wrote:</strong> <code>{request.line}</code></p>}

          {/* The argv, one stage per line, with what each name resolved to underneath.
              Both are shown because they are two different claims: $PATH decides what
              `grep` means, and a person vouching for a program should be looking at the
              binary rather than the word. */}
          {request.plan && <p className="permission-scope" data-deciding="all"><strong>Execution plan:</strong> <code>{request.plan}</code></p>}
          {request.stdin && <p className="permission-scope" data-deciding="all"><strong>Standard input:</strong> <code>{request.stdin}</code></p>}
          {!!request.shownWrites?.length && <div className="permission-scope" data-deciding="all"><strong>Files created or modified:</strong><ul>{request.shownWrites.map((path, index) => <li key={index}><code>{path}</code></li>)}</ul></div>}
          <ol className="stages" data-deciding="all">
            {request.stages.map((stage, index) => (
              <li key={index}>
                <code className="argv">{stage.display}</code>
                <span className="resolved">
                  {stage.resolved === null ? 'not found on PATH' : stage.shownBinary}
                </span>
              </li>
            ))}
          </ol>
          {/* A line the planner asked to run with no sandbox (SANDBOX-29), said straight under the
              command it is about. Both sentences are the bridge's, drawn as sent; the stylesheet
              capitalises their first letter. No standing answer is offered for such a line, and the
              Trust button stays gated on `canBeRemembered`, which the bridge sends false for it. */}
          {request.unconfined && !!request.unconfinedNote && (
            <div data-deciding="all" data-test="unconfined">
              <Alert type="warning" size="small" className="card-alert warn">
                <Icon name="shield-alert" slot="icon" />
                <p>{request.unconfinedNote}</p>
              </Alert>
            </div>
          )}

          {/* Said every time, as the terminal says it: what the programs are held to, or that they
              are held to nothing. Only `null` is "not sandboxed"; a bridge that sent no field says
              nothing rather than claim it. */}
          {request.confinement && (
            <div className="permission-scope" data-test="confinement" data-deciding="all">
              <p>{request.confinement.heading}</p>
              {!!request.confinement.shownDirectories.length && <ul>{request.confinement.shownDirectories.map((directory, index) => <li key={index}><code>{directory}</code></li>)}</ul>}
              {request.confinement.sentences.map((sentence, index) => <p key={index}>{sentence}</p>)}
            </div>
          )}
          {/* The details under the warning, kept together: what the programs may reach, and why no
              lasting answer is offered. */}
          {((request.confinement === null && !!request.notSandboxed) || (request.unconfined && !!request.notRememberedNote)) && (
            <div className="scope-notes">
              {request.confinement === null && !!request.notSandboxed && (
                <p className="permission-scope" data-test="not-sandboxed" data-deciding="all">{request.notSandboxed}</p>
              )}
              {request.unconfined && !!request.notRememberedNote && (
                <p className="permission-scope" data-test="not-remembered" data-deciding="all">{request.notRememberedNote}</p>
              )}
            </div>
          )}
          <AmbientNotice ambient={request.ambient} deciding />
          {!!lent.length && (
            <div data-deciding="all">
              <Alert type="warning" size="small" className="card-alert warn">
                <Icon name="shield-alert" slot="icon" />
                The model asked for <strong>{lent.join(', ')}</strong> to be added to every
                command in this line. Each lets a program use credentials or caches it would
                otherwise be refused. You are asked every time, and no answer is remembered.
              </Alert>
            </div>
          )}
          {request.privateValue && (
            <div data-deciding="all">
              <Alert type="warning" size="small" className="card-alert warn">
                <Icon name="shield-alert" slot="icon" />
                This line contains a value you registered as private. You are asked every time,
                whatever you answered before.
              </Alert>
            </div>
          )}
          {request.releasesPrivate && (
            <div data-deciding="all">
              <Alert type="warning" size="small" className="card-alert warn">
                <Icon name="shield-alert" slot="icon" />
                This hands your own data to the program. Whatever it does with those bytes
                happens somewhere the agent stops governing them.
              </Alert>
            </div>
          )}
          {/* Outside the fold: "Trust command and output" is a standing grant, and what it covers
              has to be readable at the moment it can be pressed, not only on hover or after a click. */}
          {answerable && decision === null && request.canBeRemembered && <p className="permission-scope" data-deciding="standing"><strong>Remembered approval:</strong> {request.vouches.map((v) => v.display).join('; ')}. Covers these exact commands and their output in this conversation.</p>}
        </DecisionCard>
      )
    }

    case 'output': {
      const { request, decision } = entry
      return (
        <DecisionCard
          className="confirm output"
          answerable={answerable}
          subject={request.command}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You let the planner read this' : 'You kept this out of the planner’s context' }}
          head={<CardHead icon="eye-on" intent="Read output" deciding
            subject={<code className="path" data-tooltip={request.command}>{request.command}</code>}
            counts={<span className="counts">{request.lines} line{request.lines === 1 ? '' : 's'}</span>}
            trust={<><LabelChip label={request.labelAxes} /><VettingVerdict vetting={request.vetting} /></>} />}
          actions={<>
            <Button
              kind="plain-faint" size="small" className="reject"
              onClick={() => onDecide('output', request.request, false)}
            >
              Keep it out
            </Button>
            <Approve onClick={() => onDecide('output', request.request, true)}>
              Let the planner read it
            </Approve>
          </>}
        >
          <VettingReason vetting={request.vetting} />
          <p className="warn" data-deciding="all">
            <Icon name="warning-triangle-filled" />
            <span>The planner has not seen this. Read it yourself before deciding: approving is
            what puts it into the model’s context, and anything in here that reads like an
            instruction will be read there as one.</span>
          </p>

          <HiddenCharacters note={request.hiddenNote} />

          {/* In full, never truncated. The answer to this question rests on the bytes, so
              a preview would be asking for an approval of what nobody saw. */}
          <pre className="preview" data-deciding="first">{request.output}</pre>
          <Collapse className="card-details" title="Details" isOpen={undefined}>
            <VettingNotice vetting={request.vetting} />
          </Collapse>
        </DecisionCard>
      )
    }

    case 'vet': {
      const { request, decision } = entry
      if (request.picture) {
        const picture = request.picture
        return <DecisionCard className="confirm vetted-read" answerable={answerable} subject={request.origin}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You allowed this file once' : 'You kept this file out' }}
          head={<CardHead icon="eye-on" intent="See once" deciding subject={<code className="path" data-tooltip={request.origin}>{request.origin}</code>}
            counts={<span className="counts">{picture.media}, {picture.bytes} bytes</span>} trust={<><LabelChip label={request.labelAxes} /><VettingVerdict vetting={request.vetting} /></>} />}
          actions={<>
            <Button kind="plain-faint" size="small" className="reject" onClick={() => onDecide('vet', request.request, false)}>Keep it out</Button>
            <Approve onClick={() => onDecide('vet', request.request, true)}>Let the planner see it once</Approve>
          </>}>
          <VettingReason vetting={request.vetting} />
          <p className="permission-scope" data-deciding="all">Expected contents: {request.expects}</p>
          <p className="warn" data-deciding="all"><Icon name="warning-triangle-filled" /><span>A model reads words in a picture that a person can miss: small, faint, or nearly the colour of what is behind them. Look for writing before letting it through.</span></p>
          {picture.media === 'application/pdf' && <p className="warn" data-deciding="all"><Icon name="warning-triangle-filled" /><span>A PDF can also hold text that no page draws, and the planner is given that text too.</span></p>}
          <p data-deciding="all">Open this copy to see what the planner would be shown. It is deleted when you answer:</p>
          <pre className="preview" data-deciding="all">{picture.path}</pre>
          <Collapse className="card-details" title="Details" isOpen={undefined}>
            <VettingNotice vetting={request.vetting} />
          </Collapse>
        </DecisionCard>
      }
      return <DecisionCard className="confirm vetted-read" answerable={answerable} subject={request.origin}
        decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You allowed this content once' : 'You kept this content out' }}
        head={<CardHead icon="eye-on" intent="Read once" deciding subject={<code className="path" data-tooltip={request.origin}>{request.origin}</code>}
          counts={<span className="counts">{request.lines} lines</span>} trust={<><LabelChip label={request.labelAxes} /><VettingVerdict vetting={request.vetting} /></>} />}
        actions={<>
          <Button kind="plain-faint" size="small" className="reject" onClick={() => onDecide('vet', request.request, false)}>Keep it out</Button>
          <Approve onClick={() => onDecide('vet', request.request, true)}>Let the planner read once</Approve>
        </>}>
        <VettingReason vetting={request.vetting} />
        <p className="permission-scope" data-deciding="all">Expected contents: {request.expects}</p>
        <HiddenCharacters note={request.hiddenNote} />
        <pre className="preview" data-deciding="first">{request.content}</pre>
        <Collapse className="card-details" title="Details" isOpen={undefined}>
          <VettingNotice vetting={request.vetting} />
        </Collapse>
      </DecisionCard>
    }
    case 'fetch': {
      const { request, decision, remember } = entry
      const allowed = remember ? `You allowed fetching from ${request.host} for this chat` : 'You allowed this fetch'
      return (
        <DecisionCard
          className={`confirm fetch ${request.ambient?.length ? 'spends' : ''}`}
          answerable={answerable}
          subject={request.url}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? allowed : 'You refused this fetch' }}
          head={<CardHead icon="globe" intent="Fetch"
            subject={<code className="path" data-deciding="first">{request.url}</code>} />}
          actions={request.maySession
            ? <FetchAnswers request={request.request} host={request.host} onDecide={onDecide} />
            : <YesOrNo kind="fetch" request={request.request} onDecide={onDecide} reject="Don’t fetch" approve="Fetch once" />}
        >
          {/* The host on a line of its own, as the agent read it out of the address. An
              address can be written so that a reader takes one name from it and the request
              goes to another, and the host is what a yes agrees to talk to. */}
          <p className="permission-scope fetch-host" data-deciding="all">
            <strong>Talking to:</strong> <code>{request.host}</code>
          </p>

          {/* Where a server sent a fetch that was approved for another host: the hop is a
              destination nobody was shown, so it is said to be one. */}
          {request.redirectedFrom && (
            <p className="permission-scope" data-deciding="all">
              Redirected from <code>{request.redirectedFrom}</code>, which is the host this fetch
              was approved for.
            </p>
          )}

          <AmbientNotice ambient={request.ambient} deciding />

          {request.privateValue && (
            <div data-deciding="all">
              <Alert type="warning" size="small" className="card-alert warn">
                <Icon name="shield-alert" slot="icon" />
                This address contains a value you registered as private. You are asked every time,
                whatever you answered before.
              </Alert>
            </div>
          )}

          <p className="permission-scope">
            What comes back stays confined however you answer: the model can pass it to a
            processor or write it to a file, and cannot read it or be told what it says.
            “Fetch once” covers this address only, and the next fetch asks again.
            {request.maySession && (
              <>
                {' '}
                “Fetch from this site for this chat” fetches any later page of{' '}
                <code>{request.host}</code> without showing it to you, until the chat ends or the
                model reads anything private, and keeps nothing after the chat.
              </>
            )}
          </p>
        </DecisionCard>
      )
    }

    case 'server': {
      const { request, decision } = entry
      return (
        <DecisionCard
          className={`confirm server ${request.runsBuildTooling ? 'builds' : ''}`}
          answerable={answerable}
          subject={`${request.language} language server`}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You started this server for the conversation' : 'You refused this server' }}
          head={<CardHead icon="laptop" intent="Start server" deciding
            subject={<span className="path server-language">{request.language} language server</span>} />}
          actions={<YesOrNo kind="server" request={request.request} onDecide={onDecide} reject="Don’t start" approve="Start for this conversation" />}
        >

          {/* The resolved path is shown because `$PATH` decides what the name runs. */}
          <p className="permission-scope" data-deciding="all">
            <strong>Program:</strong> <code>{request.program}</code>
          </p>
          {request.args.length > 0 && (
            <p className="permission-scope" data-deciding="all">
              <strong>Arguments:</strong> <code>{request.argumentsLine}</code>
            </p>
          )}
          <p className="permission-scope" data-deciding="all">
            <strong>Indexes:</strong> <code>{request.workspace}</code>
          </p>

          {/* A server a person declared runs a program this code did not choose (LSP-11). */}
          {/* A server that runs build tooling executes code from dependencies (LSP-5). */}
          {request.declared ? (
            <p className="warn" data-deciding="all">
              You declared this server yourself, so what starting it runs is not known. It may
              run code from your project and its dependencies. It runs with your own access
              and is not confined.
            </p>
          ) : request.runsBuildTooling ? (
            <p className="warn" data-deciding="all">
              Starting it runs the build tooling of its ecosystem, so code from your
              dependencies runs with your own access, the way a build or a test run does. It
              is not confined. Files it writes are not tracked, so undoing a turn in the
              terminal may not put them back.
            </p>
          ) : (
            <p className="permission-scope" data-deciding="all">
              It reads the project with your own access. Nothing is written to your project.
            </p>
          )}

          <p className="permission-scope" data-deciding="all">
            It stays running for this conversation and stops when the conversation closes.
            What it reports stays on the same footing however you answer: a place in a file
            is shown to the model, and the text at that place stays confined unless you
            vouched for the file.
          </p>
        </DecisionCard>
      )
    }

    case 'manifest': {
      const { request, decision } = entry
      return (
        <DecisionCard
          className="confirm manifest"
          answerable={answerable}
          // Folded, the task names each dropped file, in the bridge's title the run's record has.
          subject={request.title ?? request.task}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You approved this plan' : 'You declined this plan' }}
          head={<CardHead icon="list" intent="Run plan" deciding
            counts={<span className="counts">{request.steps.length} step{request.steps.length === 1 ? '' : 's'}</span>} />}
          actions={<YesOrNo kind="manifest" request={request.request} onDecide={onDecide} reject="Don’t run" approve="Run this plan" />}
        >

          <p className="permission-scope" data-deciding="all">
            <strong>You asked:</strong> {request.task}
          </p>
          {!!entry.dropped?.length && (
            <div className="manifest-dropped" data-deciding="all">
              {entry.dropped.map((item) => <DroppedChip key={item.marker} marker={item.marker} file={item.file} />)}
            </div>
          )}

          {/* Every step, in order and unshortened. The answer covers the whole plan. The agent
              numbers each line, so the list draws no numbers of its own. */}
          <ol className="manifest-steps" data-deciding="all">
            {request.steps.map((step, index) => (
              <li key={index}>
                <code>{step}</code>
              </li>
            ))}
          </ol>

          <p className="permission-scope" data-deciding="all">
            These steps run in this order, decided before anything was read. Nothing the run reads
            can add a step, drop one, or send anything anywhere this plan does not already name.
            Approving the plan answers the calls to a server’s tools it shows, and does not approve
            its writes: each write is still put to you when its step is reached, as is a call something
            else asks about, such as a rule or a server’s declaration. Nothing has been read or written yet, so
            declining leaves everything as it is. This answer covers this plan only.
          </p>

          {!!entry.unheld?.length && (
            <div className="warn" data-deciding="all">
              Permission rules other than those about a server’s tools are not applied to a plan
              run. Check the steps against the rules this conversation refuses or asks about:
              <ul>
                {entry.unheld.map((rule, index) => (
                  <li key={index}>
                    <code>{rule}</code>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </DecisionCard>
      )
    }

    case 'exposure': {
      const { request, decision } = entry
      const found = request.credentials.length
      return (
        <DecisionCard
          className="confirm exposure"
          answerable={answerable}
          subject={request.shownPath}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You sent this file to the model' : 'You kept this file back' }}
          head={<CardHead icon="key" intent="Send file" deciding
            subject={<code className="path">{request.shownPath}</code>}
            counts={<span className="counts">{found} finding{found === 1 ? '' : 's'}</span>} />}
          actions={<YesOrNo kind="exposure" request={request.request} onDecide={onDecide} reject="Keep it back" approve="Send it anyway" />}
        >

          <p className="warn" data-deciding="all">
            The model asked to read this file, and what it reads goes to whoever performs
            inference. The scan found something in it that looks like a credential. Sending
            the file discloses that value.
          </p>

          {/* Each finding as the agent wrote it: a kind, a place and a mask. The value is
              not sent to this window, so there is none here to draw. */}
          <div className="permission-scope" data-deciding="all">
            <strong>What the scan found, without any of the value:</strong>
            <ul className="exposure-findings">
              {request.credentials.map((finding, index) => (
                <li key={index}>
                  <code>{finding}</code>
                </li>
              ))}
            </ul>
          </div>

          <p className="permission-scope" data-deciding="all">
            Keeping it back keeps this file’s text from the model and changes nothing else.
            Your answer covers this file until this conversation closes. It is not saved, and
            it does not change whether the file is trusted.
          </p>
        </DecisionCard>
      )
    }

    case 'mcp-server': {
      const { request, decision, remember } = entry
      const local = request.transport === 'stdio'
      return (
        <DecisionCard
          className={`confirm mcp-server ${request.fetching.length || request.changed ? 'fetches' : ''}`}
          answerable={answerable}
          subject={request.alias}
          decided={decision === null ? null : {
            tone: decision,
            text: decision === 'reject' ? 'You left this server out of the conversation' : remember ? 'You approved this server and every server this project requests' : 'You approved this server',
          }}
          head={<CardHead icon="plug" intent="Use MCP server" deciding
            subject={<code className="path">{request.alias}</code>}
            counts={<span className="counts">{local ? 'runs on this computer' : 'remote'}</span>} />}
          actions={<ThreeAnswers
            kind="mcp-server"
            request={request.request}
            onDecide={onDecide}
            reject="Continue without it"
            approve="Use this server"
            always="Use it and all future servers in this project"
            alwaysTooltip="Servers this project requests from now on start without asking, until you run bravebot mcp forget here"
          />}
        >

          <p className="permission-scope" data-deciding="all">
            <strong>Requested by:</strong> <code>{request.requestedBy}</code>
          </p>

          {/* What the declaration runs or reaches, word by word as it was declared. A word is
              drawn as itself, so two that differ only in a space are told apart. */}
          {local ? (
            <p className="permission-scope" data-deciding="all">
              <strong>Runs:</strong>{' '}
              <code className="mcp-command">{drawCommand(request.command)}</code>
            </p>
          ) : (
            <p className="permission-scope" data-deciding="all">
              <strong>Reaches:</strong> <code className="mcp-url">{request.url}</code>
            </p>
          )}
          {request.program && (
            <p className="permission-scope" data-deciding="all">
              <strong>Program:</strong> <code>{request.program}</code>
            </p>
          )}
          {request.variables.length > 0 && (
            <p className="permission-scope" data-deciding="all">
              <strong>Receives:</strong>{' '}
              {request.variables.map((variable, index) => (
                <span key={variable.name}>
                  {index > 0 && ', '}
                  <code>{variable.name}</code>
                  {variable.stored && ' (stored)'}
                </span>
              ))}
            </p>
          )}
          {request.reads.length > 0 && (
            <div className="permission-scope" data-deciding="all">
              <strong>May read:</strong>
              <ul className="mcp-list">
                {request.reads.map((path) => (
                  <li key={path}>
                    <code>{path}</code>
                  </li>
                ))}
              </ul>
            </div>
          )}
          {request.directory && (
            <p className="permission-scope" data-deciding="all">
              <strong>Runs in, and may write:</strong> <code>{request.directory}</code>
            </p>
          )}
          <p className="permission-scope mcp-digest" data-deciding="all">
            <strong>Declaration:</strong> <code>{request.digest}</code>
          </p>

          {request.changed && (
            <p className="warn" data-deciding="all">
              This server’s declaration changed since you approved it. What it runs or reaches
              may not be what you said yes to.
            </p>
          )}
          {request.fetching.length > 0 && (
            <div className="warn" data-deciding="all">
              <ul className="mcp-list">
                {request.fetching.map((line, index) => (
                  <li key={index}>{line}</li>
                ))}
              </ul>
              Approving a server that fetches what it runs approves whatever it fetches each time
              it starts.
            </div>
          )}

          <p className="permission-scope">
            {local
              ? 'It runs confined: it reads and writes its own directory, receives only the variables named above, and starts with none of this app’s environment. '
              : 'Every request to it goes through the same network checks as any other. '}
            What it returns is kept from the model until you approve its list of tools, and each
            call to one of its tools is put to you.
          </p>
        </DecisionCard>
      )
    }

    case 'mcp-tools': {
      const { request, decision } = entry
      const count = request.tools.length
      return (
        <DecisionCard
          className={`confirm mcp-tools ${request.vetting.verdict === 'unsafe' ? 'unsafe' : ''}`}
          answerable={answerable}
          subject={request.alias}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You offered these tools to the model' : 'You kept these tools from the model' }}
          head={<CardHead icon="wrench" intent="Offer tools" deciding
            subject={<code className="path">{request.alias}</code>}
            counts={<span className="counts">{count} tool{count === 1 ? '' : 's'}</span>}
            trust={<VettingVerdict vetting={request.vetting} />} />}
          actions={<YesOrNo kind="mcp-tools" request={request.request} onDecide={onDecide} reject="Continue without them" approve="Offer these tools" />}
        >

          <VettingReason vetting={request.vetting} />

          <p className="permission-scope" data-deciding="all">
            The model will read each tool’s name, its arguments and what the server says about
            it, exactly as shown here. The descriptions are the server’s own text. Say no if one
            gives instructions.
          </p>

          {/* Each description and each value an argument takes is the server's text, drawn as text
              in a marked block, one block to a value, so none reads as this app's own words
              (SERVERS-8). */}
          <ul className="mcp-tools-list" data-deciding="all">
            {request.tools.map((tool) => (
              <li key={tool.name}>
                <code className="mcp-tool-name">{tool.name}</code>
                {tool.read_only && (
                  <p className="mcp-tool-read-only">read-only, as the server says</p>
                )}
                {tool.arguments.length > 0 && (
                  <ul className="mcp-tool-arguments">
                    {tool.arguments.map((argument, index) => (
                      <li key={index}>
                        <code>{argument.text}</code>
                        {argument.choices.map((choice, at) => (
                          <blockquote key={at} className="mcp-tool-description mcp-tool-choice" data-tooltip="Written by the server">
                            {choice}
                          </blockquote>
                        ))}
                      </li>
                    ))}
                  </ul>
                )}
                {tool.description && (
                  <blockquote className="mcp-tool-description" data-tooltip="Written by the server">
                    {tool.description}
                  </blockquote>
                )}
              </li>
            ))}
          </ul>
          {request.refused > 0 && (
            <p className="permission-scope" data-deciding="all">
              {request.refused} more tool{request.refused === 1 ? ' is' : 's are'} not listed:
              {request.refused === 1 ? ' its' : ' their'} name or arguments cannot be offered.
            </p>
          )}

          <p className="permission-scope" data-deciding="all">
            Every call to one of these tools is still put to you, or shown on a plan you approve.
            Your answer is remembered for
            this exact list, so the same list is not asked about again.
          </p>
        </DecisionCard>
      )
    }

    case 'mcp-call': {
      const { request, decision, remember } = entry
      return (
        <DecisionCard
          className="confirm mcp-call"
          answerable={answerable}
          subject={request.name}
          decided={decision === null ? null : {
            tone: decision,
            text: decision === 'reject'
              ? (request.also.length > 0 ? 'You refused this call and the later ones listed with it' : 'You refused this call')
              : remember
                ? 'You allowed this call and later ones to this tool in this project'
                : request.also.length > 0 ? 'You allowed this call and the later ones listed with it' : 'You allowed this call',
            note: entry.note,
          }}
          head={<CardHead icon="plug" intent="Call tool" deciding
            subject={<code className="path">{request.name}</code>}
            counts={<span className="counts">MCP</span>} />}
          noting={{ refusal: 'Don’t call', standing: request.mayStand, refuse: (note) => onDecide('mcp-call', request.request, false, false, note) }}
          actions={<ThreeAnswers
            kind="mcp-call"
            request={request.request}
            onDecide={onDecide}
            reject="Don’t call"
            approve="Call once"
            always={request.mayStand ? `Call, and stop asking for ${request.tool} here` : null}
            alwaysTooltip="Later calls to this tool in this project are made without asking, until you run bravebot mcp forget here"
          />}
        >

          {request.description && (
            <blockquote className="mcp-tool-description" data-tooltip="Written by the server">
              {request.description}
            </blockquote>
          )}

          {/* What the model wrote, argument by argument, as JSON. The call sends exactly this. */}
          {request.arguments.length > 0 ? (
            <dl className="mcp-arguments" data-deciding="all">
              <ArgumentRows list={request.arguments} />
            </dl>
          ) : (
            <p className="permission-scope" data-deciding="all">No arguments.</p>
          )}

          <p className="permission-scope">
            The call sends these arguments to the server. What it returns is confined: it is not
            put in the model’s context.
            {!request.mayStand && (request.askedForPrivateArguments
              ? ' This call is asked because something read earlier was private, and no stored answer covers it.'
              : request.askedByAClass
                ? ' A capability class this run is held to asks about every call to this tool, and no stored answer covers it.'
                : ' Nothing answered in this conversation can be recorded, so it cannot stop asking.')}
          </p>
          {request.also.length > 0 && (
            <div className="mcp-also" data-deciding="all">
              <p className="permission-scope">
                {request.also.length === 1
                  ? 'Your answer also covers this later call to the same tool in this round:'
                  : `Your answer also covers these ${request.also.length} later calls to the same tool in this round:`}
              </p>
              {request.also.map((later, at) => (
                <dl className="mcp-arguments" key={at}>
                  <ArgumentRows list={later} />
                </dl>
              ))}
            </div>
          )}
        </DecisionCard>
      )
    }

    case 'mcp-move': {
      const { request, decision } = entry
      return (
        <DecisionCard
          className="confirm mcp-move"
          answerable={answerable}
          subject={request.alias}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You moved this server' : 'You did not move this server' }}
          head={<CardHead icon="folder-exchange" intent="Move server"
            subject={<code className="path">{request.alias}</code>} />}
          actions={<YesOrNo kind="mcp-move" request={request.request} onDecide={onDecide} reject="Don’t move it" approve="It moved there" />}
        >

          <p className="permission-scope" data-deciding="all">
            <strong>Declared at:</strong> <code>{request.declared}</code>
          </p>
          {/* Where the reply pointed is the server's own bytes, released for this screen, so it is
              drawn in a container of its own and decides nothing until the answer. */}
          <p className="permission-scope" data-deciding="first">
            <strong>Its reply points to:</strong> <code className="mcp-destination">{request.destination}</code>
          </p>
          {/* The host and port, taken out of the address by the agent, as a fetch's host is. */}
          <p className="permission-scope fetch-host" data-deciding="all">
            <strong>Reaching:</strong> <code>{request.authority}</code>
          </p>

          <p className="warn" data-deciding="all">
            Nothing was sent there. A yes declares the server at that address and sends it what
            was being sent, and every later request to the server goes there too
            {request.mayRecord ? ', in this conversation and the next' : ' until this conversation ends'}.
            Say no unless you know the server moved.
          </p>
        </DecisionCard>
      )
    }

    case 'host': {
      const { request, decision } = entry
      const count = request.hosts.length
      return (
        <DecisionCard
          className="confirm host"
          answerable={answerable}
          subject={request.hosts.join(', ')}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You allowed these hosts for this session' : 'You kept these hosts blocked' }}
          head={<CardHead icon="globe" intent="Allow hosts" deciding
            counts={<span className="counts">{count} host{count === 1 ? '' : 's'}</span>} />}
          actions={<YesOrNo kind="host" request={request.request} onDecide={onDecide} reject="Keep them blocked" approve="Allow for this session" />}
        >

          <p className="permission-scope" data-deciding="all">
            A program this session started asked for {count === 1 ? 'a host' : 'hosts'} that
            sandbox.network.allowedHosts does not list. It was refused.
          </p>

          {/* The names are the program’s own, drawn as text, one to a row. */}
          <div className="permission-scope" data-deciding="all">
            <strong>Asked for:</strong>
            <ul className="host-list">
              {request.hosts.map((host, index) => (
                <li key={index}>
                  <code>{host}</code>
                </li>
              ))}
            </ul>
          </div>

          <p className="permission-scope" data-deciding="all">
            A yes lets every command the model runs from now until this conversation ends reach{' '}
            {count === 1 ? 'this host' : 'these hosts'}, unless sandbox.network.deniedHosts names{' '}
            {count === 1 ? 'it' : 'them'}. Run the program again afterwards. Nothing is saved, so the
            next conversation asks again.
          </p>
        </DecisionCard>
      )
    }

    case 'path': {
      const { request, decision } = entry
      const allowed = request.write ? 'reading and writing' : 'reading'
      return (
        <DecisionCard
          className="confirm path-reach"
          answerable={answerable}
          subject={request.shownPath}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? `You allowed ${allowed} this path for this conversation` : 'You kept this path out of reach' }}
          head={<CardHead icon="folder-open" intent="Let programs reach a path" deciding
            counts={<span className="counts">{request.write ? 'Read and write' : 'Read only'}</span>} />}
          actions={<YesOrNo kind="path" request={request.request} onDecide={onDecide} reject="Keep it out of reach" approve="Allow for this conversation" />}
        >

          {/* The agent's spelling of the path, drawn as sent: a byte that is not text arrives as
              \xNN and an edge space is marked, so nothing here is worked out again. It sits on a
              line of its own so that no punctuation is drawn against it. */}
          <div className="permission-scope" data-deciding="all">
            A yes lets every program this conversation starts{' '}
            <strong>{request.write ? 'read and write' : 'read'}</strong> this path, which is outside
            the workspace:
            <code className="reach-path">{request.shownPath}</code>
          </div>

          <p className="permission-scope">
            <strong>The model’s reason:</strong> {request.why}
          </p>

          <p className="permission-scope" data-deciding="all">
            This lasts until this conversation ends. Nothing is saved, so the next conversation asks
            again.
          </p>
          <p className="permission-scope" data-deciding="all">
            The folder is not marked trusted. Files in it are treated as they were before.
          </p>
        </DecisionCard>
      )
    }

    case 'plugin-hook': {
      const { request, decision } = entry
      return (
        // The folded line names the moment, the app's own word, and not the plugin, whose name is
        // drawn only inside its marked container.
        <DecisionCard
          className="confirm untrusted plugin-hook"
          answerable={answerable}
          subject={request.moment}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You allowed this plugin’s hook' : 'You refused this plugin’s hook' }}
          head={<CardHead icon="browser-extensions" intent="Run plugin hook" deciding
            trust={<Label mode="loud" color="yellow" className="trust-label"><Icon name="warning-triangle-filled" slot="icon-before" />Untrusted source</Label>} />}
          actions={<YesOrNo kind="plugin-hook" request={request.request} onDecide={onDecide} reject="Don’t run it" approve={request.records ? 'Allow and save' : 'Allow for this conversation'} />}
        >
          <HiddenCharacters note={request.hiddenNote} />

          <div className="permission-scope" data-deciding="all">
            <strong>Plugin:</strong>
            <div className="plugin-hook-name"><code>{request.plugin}</code></div>
          </div>

          <div className="permission-scope" data-deciding="all">
            <strong>Moment:</strong>
            <div className="plugin-hook-moment"><code>{request.moment}</code></div>
          </div>

          {/* Each word whole and on its own, never joined: a yes is for exactly these words. */}
          <div className="permission-scope" data-deciding="all">
            <strong>Runs, one word to a row:</strong>
            <ol className="plugin-hook-argv">
              {request.argv.map((word, index) => (
                <li key={index}>
                  <code>{word}</code>
                </li>
              ))}
            </ol>
          </div>

          <p className="permission-scope" data-deciding="all">
            This hook starts a program the plugin carries, with your own access, at
            every <code>{request.moment}</code>.
          </p>

          <p className="permission-scope" data-deciding="all">
            {request.records
              ? 'A yes is saved in ~/.bravebot/hooks-approved, so this exact hook and these plugin files are not asked about again. A no is not saved, and a later conversation asks again.'
              : 'A yes lasts until this conversation ends and is not saved. A no is not asked again in this conversation.'}
          </p>
        </DecisionCard>
      )
    }

    case 'mcp-started': {
      const { servers, notes } = entry.started
      return (
        <div className="mcp-started">
          <div className="mcp-started-head">
            <Icon name="plug" />
            <strong>
              {servers.length
                ? `MCP server${servers.length === 1 ? '' : 's'} started: ${servers.join(', ')}`
                : 'No MCP server started'}
            </strong>
          </div>
          {notes.length > 0 && (
            <ul className="mcp-list">
              {notes.map((note, index) => (
                <li key={index}>{note}</li>
              ))}
            </ul>
          )}
        </div>
      )
    }

    case 'plan-task':
      return (
        <div className="bubble user plan-task">
          <span className="plan-task-mark">Plan</span>
          {entry.text}
        </div>
      )

    case 'plan-reply':
      // Plain text in a marked container, and never formatted. What a run releases can be the
      // text of a file nobody vouched for, so it is not drawn as the agent's own words.
      return (
        <div className="plan-reply">
          <div className="plan-reply-head">
            <span className="mark">run result</span>
            <span>what the plan’s last step released</span>
          </div>
          <pre className="preview">{entry.text}</pre>
          <div className="plan-reply-foot">
            Shown to you and to no model. It is not part of this conversation.
            {entry.record && <> Saved as run <code>{entry.record}</code>.</>}
          </div>
        </div>
      )

    case 'plan-ended':
      return <PlanEnded ended={entry.ended} />

    case 'ask':
      return <Questions request={entry} answers={entry.answers} onAnswer={onAnswer} />

    case 'vouch': {
      const { request, decision } = entry
      return (
        <DecisionCard
          className="confirm vouch"
          answerable={answerable}
          subject={request.shownPath}
          decided={decision === null ? null : { tone: decision, text: decision === 'approve' ? 'You vouched for this path' : 'You left it confined' }}
          head={<CardHead icon="shield-done" intent="Vouch for" deciding
            subject={<code className="path">{request.shownPath}</code>}
            trust={<><LabelChip label={request.labelAxes} /><VettingVerdict vetting={request.vetting} /></>} />}
          actions={<>
            <Button
              kind="plain-faint" size="small" className="reject"
              onClick={() => onDecide('vouch', request.request, false)}
            >
              Leave it confined
            </Button>
            <Approve onClick={() => onDecide('vouch', request.request, true)}>
              Vouch for this path
            </Approve>
          </>}
        >
          <VettingReason vetting={request.vetting} />
          <p className="vouch-rule" data-deciding="all">
            A yes trusts <code className="path">{request.shownRule}</code> and everything beneath it.
          </p>
          <p className="warn" data-deciding="all">
            <Icon name="warning-triangle-filled" />
            <span>Vouching records a standing rule for this path, so it applies to later reads as
            well as this one. Only do it for content you know the origin of.</span>
          </p>

          <HiddenCharacters note={request.hiddenNote} />
          <pre className="preview" data-deciding="first">{request.preview}</pre>
          {request.truncated && (
            <div className="quarantine-foot">
              This is the beginning of the file, not all of it.
            </div>
          )}
          <Collapse className="card-details" title="Details" isOpen={undefined}>
            <VettingNotice vetting={request.vetting} />
          </Collapse>
        </DecisionCard>
      )
    }
  }
}

const INTENT_WORD: Record<import('../../shared/protocol').Intent, string> = { create: 'Create', overwrite: 'Overwrite', edit: 'Edit', remove: 'Delete' }

/** How much of a tool's target a line shows before it cuts from the middle. */
const TARGET_WIDTH = 72
const WHY_WIDTH = 80

/**
 * The name and value rows of an MCP call's arguments, in the order supplied, each as text. The
 * caller draws the `<dl>` around them and marks it, so every call is drawn the same way.
 */
function ArgumentRows({ list }: { list: ReadonlyArray<{ name: string; value: string }> }): React.JSX.Element {
  return <>
    {list.map((argument) => (
      <div key={argument.name}>
        <dt>
          <code>{argument.name}</code>
        </dt>
        <dd>
          <pre className="mcp-argument">{argument.value}</pre>
        </dd>
      </div>
    ))}
  </>
}

/**
 * The head every decision card shares: what kind of question it is, what it is about, how big it
 * is, and how far to trust it. The kind is an icon and a verb so the five read apart at a glance.
 */
function CardHead({ icon, intent, subject, counts, trust, deciding = false }: {
  icon: IconName
  intent: string
  subject?: React.ReactNode
  counts?: React.ReactNode
  trust?: React.ReactNode
  deciding?: boolean
}): React.JSX.Element {
  return <div className="confirm-head" data-deciding={deciding ? 'all' : undefined}>
    <Icon name={icon} className="card-kind" />
    <span className="intent">{intent}</span>
    {subject}
    {counts}
    {trust}
  </div>
}

/**
 * What a window draws above the answers of the question waiting, if anything: the desktop as a
 * client of the host puts the phones a yes would stop there. Nothing by default.
 */
export const AlongsideAnswers = createContext<React.ReactNode>(null)

/**
 * The frame of a decision card.
 *
 * Undecided, it shows the whole question and its answers. Decided, it folds to the one line that
 * says what became of it, and can be opened again to see what was agreed to. A question whose
 * turn ended keeps the whole card with `Unanswered` in the answers' place, because a fold would
 * put away evidence that was never settled. While it can still be answered, a row the window
 * supplies through `AlongsideAnswers` sits above the answers.
 */
function DecisionCard({ className, head, decided, subject, answerable, actions, noting, children }: {
  className: string
  head: React.ReactNode
  /** `note` is what went with the answer (PROMPT-12), cut to the line folded and whole opened. */
  decided: { tone: 'approve' | 'reject'; text: string; note?: string } | null
  subject?: string
  answerable: boolean
  actions: React.ReactNode
  /** Given only by the write, run and call cards: the note field's options (PROMPT-12). */
  noting?: NoteOptions
  children: React.ReactNode
}): React.JSX.Element {
  const [shown, setShown] = useState(false)
  const alongside = useContext(AlongsideAnswers)
  const settled = answerable && decided !== null
  const line = settled && decided && (
    <div className={`decided ${decided.tone}`}>
      <Icon name={decided.tone === 'approve' ? 'check-normal' : 'close'} />
      <span className="decided-text">{decided.text}</span>
      {subject && !shown && <code className="decided-subject" data-tooltip={subject}>{middleTruncate(subject, 56)}</code>}
      {decided.note && (
        <span className="decided-note" data-whole={shown} data-tooltip={shown ? undefined : decided.note}>
          with the note “{decided.note}”
        </span>
      )}
      <Button kind="plain-faint" size="tiny" className="decided-toggle" aria-expanded={shown} onClick={() => setShown((open) => !open)}>
        {shown ? 'Hide' : 'Show'}
      </Button>
    </div>
  )
  if (settled && !shown) return <div className={className} data-folded="true">{line}</div>
  return <div className={className}>
    {head}
    <div className="card-body">{children}</div>
    {answerable && decided === null && alongside}
    {!answerable ? <Unanswered /> : decided === null ? <Answers noting={noting}>{actions}</Answers> : line}
  </div>
}

/**
 * What the composer says while a question is outstanding.
 *
 * Named for the question rather than a generic "answer the prompt", because the five are
 * not interchangeable and somebody who has scrolled away needs to know what they are
 * being asked before they scroll back.
 */
function waitingOn(kind: t.Asking['kind']): string {
  switch (kind) {
    case 'confirm':
      return 'Answer the write'
    case 'run':
      return 'Answer the command'
    case 'output':
      return 'Answer the output'
    case 'vet':
      return 'Review the checked content'
    case 'fetch':
      return 'Answer the fetch'
    case 'server':
      return 'Answer the language server'
    case 'manifest':
      return 'Answer the plan'
    case 'exposure':
      return 'Answer the file with a credential'
    case 'mcp-server':
      return 'Answer the MCP server'
    case 'mcp-tools':
      return 'Answer the MCP tools'
    case 'mcp-call':
      return 'Answer the MCP call'
    case 'mcp-move':
      return 'Answer the moved MCP server'
    case 'host':
      return 'Answer the hosts'
    case 'path':
      return 'Answer the path'
    case 'plugin-hook':
      return 'Answer the plugin’s hook'
    case 'vouch':
      return 'Answer the vouch'
    case 'ask':
      return 'Answer the questions'
  }
}

function landingHint(landing: string): string {
  return landing === 'quarantined'
    ? 'not in the planner’s context; only an isolated processor can be sent to read it'
    : 'read by nothing: only its name is known'
}

/** The checker's verdict, as the label in a card's head, where it is read before the content is. */
function VettingVerdict({ vetting }: { vetting?: import('../../shared/protocol').Vetting }): React.JSX.Element {
  const verdict = vetting?.verdict
  return verdict === 'safe'
    ? <Label mode="outline" color="green" className="vetting-verdict safe">No instructions detected</Label>
    : verdict === 'unsafe'
      ? <Label mode="loud" color="red" className="vetting-verdict unsafe"><Icon name="warning-triangle-filled" slot="icon-before" />Possible instructions detected</Label>
      : <Label mode="outline" color="yellow" className="vetting-verdict">Check inconclusive</Label>
}

/**
 * What the tokens in the text below are, where some of it draws as nothing. The agent wrote each
 * such character out as `‹U+XXXX›` and worded this sentence, so this draws it and reads none of the
 * text. A row the answer waits on: the planner is given the characters themselves.
 */
function HiddenCharacters({ note }: { note?: string | null }): React.JSX.Element | null {
  if (!note) return null
  return (
    <p className="warn" data-deciding="all" data-test="hidden-characters">
      <Icon name="warning-triangle-filled" />
      <span>{note}</span>
    </p>
  )
}

/** The checker's one-sentence reason, beside the content it is about: it is the evidence for the verdict. */
function VettingReason({ vetting }: { vetting?: import('../../shared/protocol').Vetting }): React.JSX.Element | null {
  return vetting?.reason ? <p className="vetting-reason" data-deciding="all"><span className="vetting-by">Checker</span><LabelChip label={vetting.labelAxes} />{vetting.reason}</p> : null
}

/** How far to lean on the checker, under a card's Details. */
function VettingNotice({ vetting }: { vetting?: import('../../shared/protocol').Vetting }): React.JSX.Element {
  const verdict = vetting?.verdict
  return <div className={`vetting-notice ${verdict === 'safe' ? 'safe' : 'caution'}`}>
    {vetting?.detail && <p>{vetting.detail}</p>}
    <small>{!vetting ? 'No checker assessment was recorded. Review the content before deciding.' : verdict === 'safe' || verdict === 'unsafe' ? 'The checker received this content at the backend before this question. Its assessment can be wrong; you decide whether the planner may read it.' : 'The check did not complete. Content may already have reached the backend. You still decide whether the planner may read it.'}</small>
  </div>
}
