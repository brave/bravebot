import { createContext, useContext, useId, useMemo, useRef, useState, type RefObject } from 'react'
import { ShownContext, leftWords, mayAnswer, useShown, type OnScreen } from '../shown'
import { Button, Icon, Input } from '../nala'

/** The longest note the field takes, the same as the agent's `NOTE_LIMIT`. The bridge cuts it again. */
export const NOTE_LIMIT = 500

/** Why a standing answer is shut while the note field holds text (PROMPT-6, PROMPT-12). */
export const STANDING_TAKES_NO_NOTE = 'A note goes only with a plain yes or no'

/**
 * What a card that takes a note gives its answers row (PROMPT-12). `refusal` is the card's own
 * no as its button reads, which the field names; `standing` says the row holds a standing answer,
 * which a typed note shuts; `refuse` sends the plain no with the note, as Enter in the field does.
 */
export type NoteOptions = {
  refusal: string
  standing?: boolean
  refuse: (note: string) => void
}

/**
 * The note typed in an answers row, shared by its field and its buttons. There is none outside a
 * noting row.
 */
export type Noting = NoteOptions & {
  text: string
  setText: (text: string) => void
  open: boolean
  setOpen: (open: boolean) => void
}

export const NoteContext = createContext<Noting | null>(null)

/** The note typed in this answers row, or '' where the row takes none. A card sends it with a plain yes or no. */
export function useNote(): string {
  return useContext(NoteContext)?.text ?? ''
}

/**
 * The row a waiting question's answers sit in. It counts the rows the question marks as deciding
 * that have not been on screen yet, says how many are left, and the approving buttons in it wait
 * until none are (PROMPT-4). A refusal never waits.
 *
 * A card finds its rows from this row, as the `.confirm` that holds it. A question drawn anywhere
 * else, such as the body of a dialog, names the element holding its rows in `rows`.
 *
 * `noting` is given only by the write, run and call cards (PROMPT-12). It draws the note field.
 * While the field holds text, a row with a standing answer says in the same place why that
 * answer is shut, unless it is already saying how many rows are left.
 */
export function Answers({ rows, className = 'confirm-actions', noting, children }: {
  rows?: RefObject<HTMLElement | null>
  className?: string
  noting?: NoteOptions
  children: React.ReactNode
}): React.JSX.Element {
  const row = useRef<HTMLDivElement>(null)
  const counted = useShown(row, rows)
  const note = useId()
  const shown = useMemo<OnScreen>(() => ({ ...counted, note }), [counted, note])
  const [text, setText] = useState('')
  const [open, setOpen] = useState(false)
  const left = leftWords(shown)
  const words = left ?? (noting?.standing && text.trim() !== '' ? STANDING_TAKES_NO_NOTE : null)
  const context = useMemo<Noting | null>(
    () => noting ? { ...noting, text, setText, open, setOpen } : null,
    [noting, text, open],
  )
  return (
    <div className={className} ref={row}>
      <NoteContext.Provider value={context}>
        {context && <NoteField />}
        {words && <span className={left ? 'shown-left' : 'shown-left answer-note-standing'} id={note}>{words}</span>}
        <ShownContext.Provider value={shown}>{children}</ShownContext.Provider>
      </NoteContext.Provider>
    </div>
  )
}

/**
 * The "Add a note" toggle and, once it is pressed, a one-line field above the buttons. Nothing
 * opens it but the toggle, so stray typing never lands in it. Open, the toggle reads "Remove note"
 * in the same width, and pressing it, or Esc in the field, closes and clears the field and answers
 * nothing. Enter sends the plain no with what was typed, as the terminal's field starts as the no,
 * and the line under the field names that no. The yes with a note is the card's own plain approve
 * button, which waits as it always does.
 */
export function NoteField(): React.JSX.Element | null {
  const noting = useContext(NoteContext)
  const toggle = useRef<HTMLElement>(null)
  const field = useId()
  if (!noting) return null
  const { text, setText, open, setOpen, refuse, refusal } = noting
  const sends = `Enter sends it with “${refusal}”`
  const close = () => {
    setText('')
    setOpen(false)
    toggle.current?.focus()
  }
  const onKeyDown = ({ innerEvent }: { innerEvent: Event }) => {
    const key = (innerEvent as KeyboardEvent).key
    if (key === 'Escape') { innerEvent.preventDefault(); innerEvent.stopPropagation(); close() }
    if (key === 'Enter') { innerEvent.preventDefault(); innerEvent.stopPropagation(); refuse(text) }
  }
  return (
    <>
      <Button ref={toggle} kind="plain-faint" size="small" className="answer-note-toggle" aria-expanded={open}
        aria-controls={open ? field : undefined} data-test="answer-note-toggle"
        onClick={() => open ? close() : setOpen(true)}>
        <Icon name="message-bubble-text" slot="icon-before" />
        {/* Both labels hold the space, so the toggle keeps its width when it opens. */}
        <span className="answer-note-label" data-open={open}><span>Add a note</span><span>Remove note</span></span>
      </Button>
      {open && (
        <div className="answer-note" id={field}>
          <Input autofocus size="small" className="answer-note-input" value={text} maxlength={NOTE_LIMIT}
            aria-description={sends} data-test="answer-note-input"
            onInput={({ value }) => setText(value.slice(0, NOTE_LIMIT))} onKeyDown={onKeyDown}>
            Sent with your answer to the planner
          </Input>
          <span className="answer-note-hint" aria-hidden="true">{sends}</span>
        </div>
      )}
    </>
  )
}

/**
 * Whether an approving button is open, the note saying why not and its id, and `press`, which
 * measures once more before it answers, so a row scrolled away since the last count stops it.
 */
function useApproval(standing: boolean, onClick: () => void): {
  open: boolean
  words: string | undefined
  reason: string | undefined
  press: () => void
} {
  const shown = useContext(ShownContext)
  // A standing answer never carries a note (PROMPT-6), so it is shut while one is typed rather
  // than sent with the note dropped.
  const note = useNote()
  const noted = standing && note.trim() !== ''
  const waiting = !mayAnswer(shown, standing)
  const open = !waiting && !noted
  const words = waiting ? leftWords(shown) ?? undefined : noted ? STANDING_TAKES_NO_NOTE : undefined
  return { open, words, reason: waiting && words ? shown.note : undefined, press: () => { if (open && shown.now(standing)) onClick() } }
}

/** An approving Leo button. `standing` is an answer that also covers later questions. */
export function Approve({ kind = 'filled', size = 'small', className = 'approve', standing = false, tooltip, onClick, children, 'data-test': dataTest }: {
  kind?: 'filled' | 'outline'
  size?: 'small' | 'medium'
  className?: string
  standing?: boolean
  tooltip?: string
  onClick: () => void
  children: React.ReactNode
  'data-test'?: string
}): React.JSX.Element {
  const { open, words, press } = useApproval(standing, onClick)
  // The note's id would not resolve inside the button's shadow root, so its words go across instead.
  return (
    <Button kind={kind} size={size} className={className} data-tooltip={tooltip} isDisabled={!open} aria-disabled={!open}
      aria-description={words} onClick={press} data-test={dataTest}>
      {children}
    </Button>
  )
}
