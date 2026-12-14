import { providerLogo } from '../../shared/accounts'
import type { ModelOption } from '../../shared/protocol'
import { Icon, type IconName } from '../nala'
import { visibleFormatting } from '../visible-text'

/**
 * What a model's row shows, in the model picker and in the question of which account model a
 * conversation uses: the service's mark where the list holds more than one service, the name with
 * its tooltip, the details with the context size among them, and the check on the selected row.
 * What selects a row, and which details beside the context size it lists, are the caller's.
 *
 * The name and the details are shown with their formatting characters written out
 * ({@link visibleFormatting}), since both come from a service's listing.
 */
export function ModelOptionBody({ row, marked, selected, before = [], after = [] }: {
  row: ModelOption
  marked: boolean
  selected: boolean
  /** Details said ahead of the context size. */
  before?: (string | null)[]
  /** Details said after it. */
  after?: (string | null)[]
}): React.JSX.Element {
  const name = visibleFormatting(row.name)
  const context = row.contextWindow ? `${row.contextWindow.toLocaleString()} context tokens` : null
  return <>
    {marked && <Icon className="model-provider-mark" name={providerLogo(row.providerKey) as IconName} aria-hidden="true" data-test="model-provider-mark" />}
    <span className="model-description">
      <span className="model-name" data-tooltip={name}>{name}</span>
      <span className="model-detail">{visibleFormatting([...before, context, ...after].filter(Boolean).join(' · '))}</span>
    </span>
    <span className="model-check" aria-hidden="true">{selected ? <Icon name="check-normal" /> : null}</span>
  </>
}
