import type { ConfirmRequest, Intent } from '../../shared/protocol'
import * as t from '../transcript'
import { Alert, Icon, Label, type IconName } from '../nala'
import { Diff } from './Diff'
import { LabelChip } from './LabelChip'

/*
 * What a person is shown about one write before it happens. The approval card in the conversation
 * and the checkouts dialog both draw it from here, so content nobody vouched for is marked the
 * same way in each.
 */

export const INTENT_WORD: Record<Intent, string> = { create: 'Create', overwrite: 'Overwrite', edit: 'Edit', remove: 'Delete' }

/**
 * The head every decision card shares: what kind of question it is, what it is about, how big it
 * is, and how far to trust it. The kind is an icon and a verb so the five read apart at a glance.
 */
export function CardHead({ icon, intent, subject, counts, trust, deciding = false }: {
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

/** The head of a write: what it does, to which file, how many lines, and whether it is untrusted. */
export function WriteHead({ request }: { request: ConfirmRequest }): React.JSX.Element {
  const stats = t.diffStats(request.changes)
  return <CardHead icon="edit-box" intent={INTENT_WORD[request.intent]} deciding
    subject={<code className="path" data-tooltip={request.shownPath}>{request.shownPath}</code>}
    counts={<span className="counts" aria-label={`${stats.added} added, ${stats.removed} removed`}><span className="stat added">+{stats.added}</span><span className="stat removed">−{stats.removed}</span></span>}
    trust={request.untrusted && <Label mode="loud" color="yellow" className="trust-label"><Icon name="warning-triangle-filled" slot="icon-before" />Untrusted source</Label>} />
}

/**
 * The server's note where the content holds characters the screen does not show as they sit in the
 * text. A row the answer waits on: the planner is given the characters themselves.
 */
export function HiddenCharacters({ note }: { note?: string | null }): React.JSX.Element | null {
  if (!note) return null
  return (
    <p className="warn" data-deciding="all" data-test="hidden-characters">
      <Icon name="warning-triangle-filled" />
      <span>{note}</span>
    </p>
  )
}

/** The warnings about a write, the processor's remark, and the diff. `review` is the line under the larger diff view's title. */
export function WriteEvidence({ request, review }: { request: ConfirmRequest; review?: string }): React.JSX.Element {
  return <>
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
    <Diff changes={request.changes} path={request.path} shownPath={request.shownPath} untrusted={request.untrusted} deciding review={review} />
  </>
}
