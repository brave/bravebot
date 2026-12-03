import { useEffect, useRef, useState } from 'react'
import type { SessionAgent } from '../../shared/protocol'
import { Button, ButtonMenu, Icon } from '../nala'
import { useFocusReturn, useMenuItemRoles } from '../hooks'
import { RequestFailed } from '../rewind'
import { call } from '../rpc'

/** What a chat with no pick runs under: a name and its source, or `null` for no agent. */
export type DefaultAgent = { definition: string; source: SessionAgent['source'] } | null

/**
 * The default a `session.agent` answer says, or `undefined` where a pick hides it: the answer then
 * carries the picked name alone.
 */
export function defaultOf({ definition, source }: SessionAgent): DefaultAgent | undefined {
  if (source === 'chosen') return undefined
  return definition === null ? null : { definition, source }
}

/** What the Default row says beneath its title. */
export function defaultSubtitle(fallback: DefaultAgent | undefined): string {
  if (fallback === undefined) return 'What this chat uses without a pick'
  if (fallback === null) return 'No agent'
  return fallback.source === 'setting' ? `${fallback.definition}, from the agent setting` : `${fallback.definition}, saved with this chat`
}

/** The sentence the tooltip and the accessible name give. `locked` is once a turn has begun. */
export function agentSentence({ definition }: SessionAgent, locked: boolean): string {
  if (locked) return `Agent: ${definition ?? 'none'}. It cannot be changed after the first turn`
  return definition === null
    ? 'Agent: none. One can be picked for every turn until the first turn'
    : `Agent: ${definition}. It runs every turn, and can be changed until the first turn`
}

/**
 * The agent every turn of a project chat runs under (ADDRESS-2, ADDRESS-3), in the composer toolbar.
 *
 * What it lists is what `session.agent` answers, read again when the session, the trust answer or
 * the running flag changes, and when a turn starts or settles the agent. What the bridge refuses is
 * said beside the control until the next answer.
 */
export function AgentPicker({ session, askingTrust, running }: {
  session: string
  askingTrust: boolean
  running: boolean
}): React.JSX.Element | null {
  const [read, setRead] = useState<SessionAgent | null>(null)
  const [fallback, setFallback] = useState<DefaultAgent | undefined>(undefined)
  const [refused, setRefused] = useState<string | null>(null)

  const took = (answer: SessionAgent) => {
    setRead(answer)
    setRefused(null)
    const known = defaultOf(answer)
    if (known !== undefined) setFallback(known)
  }

  useEffect(() => {
    let current = true
    const ask = () => {
      call<SessionAgent>('session.agent', { session })
        .then((answer) => { if (current) took(answer) })
        // A session the bridge does not hold has no agent to pick.
        .catch(() => { if (current) setRead(null) })
    }
    ask()
    const unsubscribe = window.bravebot.onEvent((message) => {
      if (message.session === session && (message.event === 'session.agent' || message.event === 'turn.started')) ask()
    })
    return () => { current = false; unsubscribe() }
  }, [session, askingTrust, running])

  const pick = async (name: string | null) => {
    try {
      took(await call<SessionAgent>('session.agent', { session, name }))
    } catch (error) {
      setRefused(error instanceof RequestFailed ? error.reason : String(error))
    }
  }

  if (!read) return null
  return <AgentMenu read={read} fallback={fallback} running={running} refused={refused} onPick={(name) => void pick(name)} />
}

/**
 * The control for what `session.agent` answered: a menu before the first turn, and the name alone
 * once a turn runs or has fixed it. Nothing where no agent can be picked and none is in force.
 */
export function AgentMenu({ read, fallback, running, refused, onPick }: {
  read: SessionAgent
  fallback: DefaultAgent | undefined
  running: boolean
  refused: string | null
  onPick: (name: string | null) => void
}): React.JSX.Element | null {
  const locked = read.fixed || running
  const { definition } = read
  const sentence = agentSentence(read, locked)
  // A bot's chat runs under the bot's own agent, which its page names.
  if (read.source === 'bot') return null

  const control = !locked
    ? (definition !== null || read.offered.length > 0)
      && <AgentChoice read={read} fallback={fallback} sentence={sentence} onPick={onPick} />
    : definition !== null && (
      <span className="agent-fixed" tabIndex={0} data-tooltip={sentence} data-test="agent-fixed" data-agent={definition}>
        <Icon name="robot" />
        <span className="agent-current" aria-hidden="true">{definition}</span>
        <span className="visually-hidden">{sentence}</span>
      </span>
    )
  if (!control && !refused) return null
  return (
    <span className="agent-picker">
      {control}
      {refused && <span className="agent-refused" role="alert" data-test="agent-refused">{refused}</span>}
    </span>
  )
}

/** The trigger and its menu, a component of their own so that the hooks on the trigger start with it. */
function AgentChoice({ read, fallback, sentence, onPick }: {
  read: SessionAgent
  fallback: DefaultAgent | undefined
  sentence: string
  onPick: (name: string | null) => void
}): React.JSX.Element {
  const [open, setOpen] = useState(false)
  const trigger = useRef<HTMLElement>(null)
  const { onClose, restoreFocus } = useFocusReturn(trigger)
  const name = read.definition ?? ''

  // Leo's React wrapper sets these once, when the host is made.
  useEffect(() => {
    const button = trigger.current
    if (!button) return
    button.setAttribute('aria-label', sentence)
    button.setAttribute('aria-expanded', String(open))
    button.setAttribute('data-tooltip', sentence)
    button.setAttribute('data-agent', name)
  }, [sentence, open, name])

  // Leo stamps `role="menuitem"` on every item when the menu opens. These are one radio group.
  useMenuItemRoles(trigger)

  const picked = read.source === 'chosen' ? read.definition : null
  const row = (option: string | null) => {
    const checked = option === picked
    return (
      <leo-menu-item key={option ?? ''} data-role="menuitemradio" aria-checked={checked ? 'true' : 'false'}
        data-test={option === null ? 'agent-default' : `agent-option-${option}`}
        onClick={() => { if (!checked) onPick(option) }}>
        <span className="menu-icon-row">
          <span className="menu-text">
            <span className="menu-title">{option ?? 'Default'}</span>
            {option === null && <span className="menu-subtitle">{defaultSubtitle(fallback)}</span>}
          </span>
          <span className="menu-check" aria-hidden="true">{checked && <Icon name="check-normal" />}</span>
        </span>
      </leo-menu-item>
    )
  }

  return (
    <ButtonMenu className="agent-menu" isOpen={open} placement="top-end" positionStrategy="fixed"
      onClose={onClose}
      onChange={({ isOpen }) => { setOpen(isOpen); if (!isOpen) restoreFocus() }}>
      <Button ref={trigger} slot="anchor-content" kind="plain-faint" size="tiny" className="agent-trigger"
        aria-label={sentence} aria-haspopup="menu" aria-expanded={open} data-tooltip={sentence}
        data-test="agent-trigger" data-agent={name}>
        <Icon name="robot" slot="icon-before" />
        <span className="agent-current">{read.definition ?? 'No agent'}</span>
        <Icon name="carat-down" slot="icon-after" />
      </Button>
      {row(null)}
      {read.offered.map((option) => row(option))}
    </ButtonMenu>
  )
}
