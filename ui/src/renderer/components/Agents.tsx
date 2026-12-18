import { useEffect, useState } from 'react'
import type { AgentSettings } from '../../shared/agent-settings'
import { showToast } from '../toasts'
import { Modal } from './Modal'
import { Button, Icon } from '../nala'
import type { AgentEntry } from '../../shared/protocol'

const STATE: Record<AgentEntry['state'], string> = {
  working: 'Working',
  finished: 'Finished',
  failed: 'Did not finish',
}

/**
 * The agents this conversation has started, each with its kind, what it was asked and where it
 * stands (VIEW-36). A finished agent's row adds the driver's note with its counts of commands and
 * writes (GROUND-3), drawn as sent. What an agent printed or reported is not here: the window is
 * never sent it.
 */
export function Agents({ agents, onClose, session, hasBoard }: {
  agents: readonly AgentEntry[]
  onClose: () => void
  session?: string
  hasBoard?: boolean
}): React.JSX.Element {
  const [swarm, setSwarm] = useState(false)
  useEffect(() => {
    let current = true
    setSwarm(false)
    if (!hasBoard) {
      void window.bravebot.request<AgentSettings>('settings.inspect', { session })
        .then(result => { if (current) setSwarm(result.ok?.swarm?.enabled === true) })
        .catch(() => {}) // Guidance is optional when settings are unavailable.
    }
    return () => { current = false }
  }, [session, hasBoard])
  const example = 'Use a team board to review the API and desktop separately, then compare the findings.'
  return <Modal title="Agents" size="md" onClose={onClose} className="agents-view"
    subtitle="Agents this conversation has started. Open a turn in the conversation to read what one did."
    actions={<Button kind="filled" onClick={onClose} data-test="agents-done">Done</Button>}>
    {agents.length === 0
      ? <p className="grant-empty"><Icon name="robot" />No agents have started in this conversation.</p>
      : <ul className="grant-list agent-list">{agents.map((agent, index) => <li key={index} className="grant-row" data-state={agent.state}>
        <Icon name="robot" />
        <div className="grant-text">
          <strong className="grant-path">{agent.kind} <span className="agent-id">{agent.id}</span></strong>
          <span className="grant-meta">{agent.task}</span>
          {agent.note !== null && <span className="grant-meta agent-note" data-test="agent-note">{agent.note}</span>}
        </div>
        <span className="agent-state" data-state={agent.state}>{STATE[agent.state]}</span>
      </li>)}</ul>}
    {swarm && !hasBoard && <div className="settings-box" data-test="swarm-guidance">
      <strong>Swarm mode is on</strong>
      <p>When the planner creates a team board, you can open it from the conversation header.</p>
      <div className="swarm-example"><span>{example}</span>
        <Button size="tiny" kind="outline" data-test="swarm-copy-example" onClick={() => {
          void navigator.clipboard.writeText(example).then(
            () => showToast('Prompt copied'),
            () => showToast('Could not copy. Select the example and copy it manually.'),
          )
        }}>
          <Icon name="copy" slot="icon-before" />Copy prompt
        </Button>
      </div>
    </div>}
  </Modal>
}
