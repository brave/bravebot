import { useId, useState } from 'react'
import type { ModelOption } from '../../shared/protocol'
import { t } from '../i18n'
import { Button } from '../nala'
import { Modal } from './Modal'
import { ModelOptionBody } from './ModelOptionBody'
import { ModelWarnings } from './ModelWarnings'

/**
 * Which of the stored accounts' models a conversation uses, asked where nothing configured serves
 * its model and the person picked none (CHATGPT-16, BACKEND-39). The rows are the ones the
 * accounts' listings offered, as `models.startOn` gave them.
 *
 * Nothing is selected when the dialog opens, and only Use picks, so the window never chooses a
 * model for the person and no single key press does. Not now and Escape decline.
 *
 * Where no account offered a row there is nothing to choose: the dialog says only why, in the
 * window's sentence for each listing with its way to sign in again, and Close and Escape dismiss it
 * as Not now does.
 */
export function PickAccountModel({ heading, rows, warnings, warningCommands, session, onUse, onDecline }: {
  heading: string | null
  rows: ModelOption[]
  warnings: string[]
  warningCommands?: (string | null)[]
  session?: string
  onUse: (model: string) => void
  onDecline: () => void
}): React.JSX.Element {
  const id = useId()
  const [selected, setSelected] = useState<number | null>(null)
  const marked = new Set(rows.map((row) => row.providerKey)).size > 1

  const move = (event: React.KeyboardEvent) => {
    const last = rows.length - 1
    const next = ({
      ArrowDown: selected === null ? 0 : Math.min(selected + 1, last),
      ArrowUp: selected === null ? last : Math.max(selected - 1, 0),
      Home: 0,
      End: last,
    } as Record<string, number>)[event.key]
    if (next === undefined) return
    event.preventDefault()
    setSelected(next)
    document.getElementById(`${id}-option-${next}`)?.scrollIntoView({ block: 'nearest' })
  }

  if (rows.length === 0) {
    return <Modal title={t.uiPickAccountModelNoneTitle()} size="md" className="pick-account-model" onClose={onDecline}
      actions={<Button kind="filled" onClick={onDecline} data-test="pick-account-model-close">{t.uiPickAccountModelClose()}</Button>}>
      <ModelWarnings warnings={warnings} commands={warningCommands} session={session} />
    </Modal>
  }

  const chosen = selected === null ? null : rows[selected]
  return <Modal title={t.uiPickAccountModelTitle()} subtitle={heading ?? undefined} subtitleId={`${id}-heading`} size="md" list
    className="pick-account-model" onClose={onDecline}
    actions={<>
      <Button kind="plain-faint" onClick={onDecline} data-test="pick-account-model-not-now">{t.uiPickAccountModelNotNow()}</Button>
      <Button kind="filled" isDisabled={!chosen} onClick={() => { if (chosen) onUse(chosen.id) }} data-test="pick-account-model-use">{t.uiPickAccountModelUse()}</Button>
    </>}>
    <ModelWarnings warnings={warnings} commands={warningCommands} session={session} />
    <div className="pick-account-model-list" role="listbox" tabIndex={0} aria-labelledby={`${id}-heading`}
      aria-activedescendant={selected === null ? undefined : `${id}-option-${selected}`}
      onKeyDown={move} data-test="pick-account-model-list">
      {rows.map((row, index) => (
        <leo-option key={`${row.providerKey}:${row.id}`} id={`${id}-option-${index}`} value={row.id}
          role="option" aria-selected={index === selected ? 'true' : 'false'}
          data-current={index === selected ? 'true' : undefined} data-provider={row.providerKey}
          data-test="pick-account-model-row"
          onClick={() => setSelected(index)}>
          <ModelOptionBody row={row} marked={marked} selected={index === selected} before={[row.id]} />
        </leo-option>
      ))}
    </div>
  </Modal>
}
