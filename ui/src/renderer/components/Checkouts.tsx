import { useEffect, useRef, useState } from 'react'
import type { CheckoutDiff, CheckoutList, CheckoutRow } from '../../shared/protocol'
import { shortCommit, sizeWords, writtenLines } from '../checkouts'
import { useDelayedFlag } from '../hooks'
import { call } from '../request'
import { Alert, Button, Icon } from '../nala'
import { Modal } from './Modal'
import { Skeleton } from './Skeleton'
import { WriteEvidence, WriteHead } from './WriteEvidence'

const REVIEW = 'Review the supplied changes here. Nothing is written until you apply the checkout and approve each file.'

/** The kept checkouts, a row each. */
export function CheckoutRows({ rows, disabled, onShow, onApply }: {
  rows: CheckoutRow[]
  disabled: boolean
  onShow: (id: string) => void
  onApply: (id: string) => void
}): React.JSX.Element {
  if (rows.length === 0) {
    return <p className="grant-empty"><Icon name="folder-open" />This conversation keeps no checkout. A delegate given one keeps it when something was done in it.</p>
  }
  return <ul className="grant-list">{rows.map((row) => <li key={row.id} className="grant-row checkout-row" data-test={`checkout-${row.id}`}>
    <div className="grant-text">
      <span className="checkout-name"><strong>{row.id}</strong> at commit <code data-tooltip={row.commit}>{shortCommit(row.commit)}</code></span>
      <code data-tooltip={row.path}>{row.path}</code>
      {writtenLines(row).map((line) => <span key={line} className="checkout-written">{line}</span>)}
      <span className="grant-meta">{sizeWords(row.sizeBytes, row.sizeWhole)} · {row.applied ? 'Already brought back' : 'Not brought back'}</span>
    </div>
    <div className="checkout-actions">
      <Button size="small" kind="plain-faint" isDisabled={disabled} onClick={() => onShow(row.id)} data-test={`checkout-show-${row.id}`} aria-label={`Show changes in ${row.id}`}>Show changes</Button>
      <Button size="small" kind="outline" isDisabled={disabled} onClick={() => onApply(row.id)} aria-label={`Apply ${row.id}`}>Apply</Button>
    </div>
  </li>)}</ul>
}

/**
 * What applying a checkout would ask about. Each file is drawn as its approval card draws it, with
 * nothing to answer, so content nobody vouched for carries the same marks here.
 */
export function CheckoutChanges({ diff }: { diff: CheckoutDiff }): React.JSX.Element {
  return <div className="checkout-changes">
    {diff.files.length === 0 && <p className="grant-empty"><Icon name="file-text" />Applying {diff.id} would ask about no file.</p>}
    {diff.files.map((file) => <div key={file.path} className={`confirm ${file.untrusted ? 'untrusted' : ''}`} data-test="checkout-file">
      <WriteHead request={file} />
      <div className="card-body"><WriteEvidence request={file} review={REVIEW} /></div>
    </div>)}
    {diff.left.length > 0 && <section className="grant-section" data-test="checkout-left">
      <h3>Not offered</h3>
      {diff.left.map((line, index) => <p key={index} className="grant-note">{line}</p>)}
    </section>}
  </div>
}

const sentence = (error: unknown): string => error instanceof Error ? error.message : String(error)

export function Checkouts({ session, running, onClose }: { session: string; running: boolean; onClose: () => void }): React.JSX.Element {
  const [rows, setRows] = useState<CheckoutRow[] | null>(null)
  /** The checkout whose changes are on screen or being read, or null for the list. */
  const [shown, setShown] = useState<string | null>(null)
  const [diff, setDiff] = useState<CheckoutDiff | null>(null)
  const [problem, setProblem] = useState('')
  /** Why the list could not be read, held apart so reading it again clears no other error. */
  const [listProblem, setListProblem] = useState('')
  const [applying, setApplying] = useState(false)
  // Only the latest read of changes may draw, so one given up on cannot replace a later one.
  const reading = useRef(0)
  const failure = problem || (shown === null ? listProblem : '')
  const loading = !failure && (shown === null ? rows === null && !running : diff === null)
  const showLoading = useDelayedFlag(loading)

  // The bridge refuses a read while a turn runs, so the list is read when none does.
  useEffect(() => {
    if (running) return
    let current = true
    setListProblem('')
    call<CheckoutList>('checkouts.list', { session })
      .then((list) => { if (current) setRows(list.checkouts) })
      .catch((error) => { if (current) setListProblem(sentence(error)) })
    return () => { current = false }
  }, [session, running])

  const show = (id: string) => {
    const read = ++reading.current
    setShown(id)
    setDiff(null)
    setProblem('')
    call<CheckoutDiff>('checkouts.diff', { session, id })
      .then((answer) => { if (read === reading.current) setDiff(answer) })
      .catch((error) => { if (read === reading.current) setProblem(sentence(error)) })
  }

  const back = () => {
    reading.current += 1
    setShown(null)
    setDiff(null)
    setProblem('')
  }

  // The dialog closes once the apply has started: its questions are asked in the conversation.
  const apply = async (id: string) => {
    setApplying(true)
    setProblem('')
    try {
      await call('checkouts.apply', { session, id })
      onClose()
    } catch (error) {
      setProblem(sentence(error))
      setApplying(false)
    }
  }

  const disabled = running || applying

  return <Modal title={shown === null ? 'Checkouts' : `Changes in ${shown}`} size="lg" onClose={onClose} className="checkout-settings"
    subtitle={shown === null
      ? 'Copies of the project that delegates worked in. Applying one asks about each file.'
      : 'What applying it would ask about. Nothing has been written.'}
    actions={shown === null
      ? <Button kind="filled" onClick={onClose} data-test="checkouts-done">Done</Button>
      : <>
        <Button kind="plain-faint" className="modal-leading" onClick={back}>Back</Button>
        <Button kind="outline" onClick={onClose}>Close</Button>
        <Button kind="filled" isDisabled={disabled || !diff || diff.files.length === 0} onClick={() => void apply(shown)} data-test="checkout-apply">Apply</Button>
      </>}>
    {failure && <Alert type="error" size="small" role="alert">{failure}</Alert>}
    {running && <p className="grant-note" role="status">Wait for the current turn to finish before reading or applying a checkout.</p>}
    {loading && <Skeleton label={shown === null ? 'Loading checkouts…' : 'Reading changes…'} count={2} delayed={!showLoading} />}
    {shown === null && rows && <CheckoutRows rows={rows} disabled={disabled} onShow={show} onApply={(id) => void apply(id)} />}
    {shown !== null && diff && <CheckoutChanges diff={diff} />}
  </Modal>
}
