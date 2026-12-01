import { useEffect, useRef, useState } from 'react'
import { standingSentence, TRUST_AGAIN, type ListedMemory } from '../../shared/memory-listing'
import { useDelayedFlag, useFitTextArea } from '../hooks'
import { Alert, Button, Collapse, Icon, TextArea } from '../nala'
import { FittedPath } from './FittedPath'
import { Modal } from './Modal'
import { Skeleton } from './Skeleton'

type Revision = { at: number; text: string; source: string }

/** A `memory.list` that failed: the sentence saying why, and the bridge's error code if any. */
export type ListingFailed = { problem: string; code: string | null }

/**
 * The memory a bot keeps in one folder: the top of the text as it is, and a dialog that changes it.
 *
 * The text is shown raw rather than rendered, because it is the bot's own file and what is in it
 * is what the next conversation reads. The dialog holds the editor, earlier versions and reset.
 *
 * `listed` is what a session open in this folder lists for the bot's definition (MEMORY-12):
 * `'asking'` while it is asked, a `ListingFailed` when the session could not list it, and null when
 * no session is known. A memory the map withholds is neither read nor shown nor edited here; the
 * panel says why instead. Nor is one whose listing failed, since the map may withhold it: the panel
 * says why and offers `onAskAgain`.
 */
export function BotMemory({ slug, directory, listed = null, onAskAgain }: {
  slug: string
  directory: string
  listed?: ListedMemory | ListingFailed | null | 'asking'
  onAskAgain?: () => void
}): React.JSX.Element {
  const [text, setText] = useState<string | null>(null)
  const [history, setHistory] = useState<Revision[]>([])
  const [problem, setProblem] = useState('')
  const [busy, setBusy] = useState(true)
  const [open, setOpen] = useState(false)
  const failed = listed !== null && listed !== 'asking' && 'problem' in listed ? listed : null
  const withheld = listed !== null && listed !== 'asking' && !('problem' in listed) && listed.standing === 'withheld' ? listed : null
  const reading = listed === 'asking' ? 'asking' : failed ? 'unknown' : withheld ? 'withheld' : 'read'
  const shut = !!withheld || !!failed
  const loading = busy && !open
  const showLoading = useDelayedFlag(loading)
  useEffect(() => {
    if (reading === 'asking') return
    if (reading === 'withheld' || reading === 'unknown') { setText(null); setHistory([]); setOpen(false); setBusy(false); return }
    let gone = false
    // In turn, because reading the memory may tidy it, and the version that replaces is in the history.
    void window.bravebot.readBotMemory(slug, directory).then(async (memory) => {
      const revisions = await window.bravebot.readMemoryHistory(slug, directory)
      if (!gone) { setText(memory); setHistory(revisions) }
    }).catch(() => { if (!gone) setProblem('Memory could not be loaded.') }).finally(() => { if (!gone) setBusy(false) })
    return () => { gone = true }
  }, [slug, directory, reading])
  const save = async (value: string): Promise<boolean> => {
    setBusy(true); setProblem('')
    try {
      const saved = await window.bravebot.editBotMemory(slug, directory, value, text)
      document.dispatchEvent(new CustomEvent('bravebot:memory-edited', { detail: slug }))
      setText(saved)
      setHistory(await window.bravebot.readMemoryHistory(slug, directory))
      return true
    } catch (error) {
      setProblem(String(error))
      return false
    } finally { setBusy(false) }
  }
  return <section className="bot-memory-panel" data-test="bot-memory" aria-labelledby={`memory-${slug}`}>
    <span className="bot-field-label" id={`memory-${slug}`}>Memory</span>
    {problem && !open && <Alert type="error" size="small" role="alert">{problem}</Alert>}
    {loading && <Skeleton label="Loading…" kind="lines" count={3} delayed={!showLoading} />}
    {failed
      ? <Alert type="warning" size="small" className="memory-withheld" data-test="memory-unlisted" hasActions={!!onAskAgain}>
        <Icon name="warning-triangle-outline" slot="icon" />
        <span className="memory-withheld-standing">{failed.problem}</span>
        {onAskAgain && <div slot="actions">
          <Button size="small" kind="plain-faint" onClick={onAskAgain} data-test="memory-ask-again">Refresh</Button>
        </div>}
      </Alert>
      : withheld
      ? <Alert type="warning" size="small" className="memory-withheld" data-test="memory-withheld">
        <Icon name="warning-triangle-outline" slot="icon" />
        <span className="memory-withheld-standing">{standingSentence(withheld)}</span>
        <FittedPath path={withheld.path} className="memory-withheld-path" />
        {withheld.recorded && <span className="memory-withheld-standing" data-test="memory-trust-again">{TRUST_AGAIN}</span>}
      </Alert>
      : <pre className="bot-memory"><span className="memory-excerpt">{text || (loading ? '' : 'Nothing remembered yet.')}</span></pre>}
    <div className="memory-actions">
      {/* A disabled control shows no tooltip of its own, so the reason hangs on what holds it. */}
      <span className="memory-edit-hold" data-tooltip={withheld ? 'Memory is withheld from this bot' : failed ? 'Memory standing is not known yet' : undefined}>
        <Button size="small" kind="outline" isDisabled={busy || shut} onClick={() => setOpen(true)} data-test="memory-edit">Edit memory</Button>
      </span>
    </div>
    {open && !shut && <MemoryDialog text={text} history={history} busy={busy} problem={problem} onSave={save} onClose={() => setOpen(false)} />}
  </section>
}

function MemoryDialog({ text, history, busy, problem, onSave, onClose }: {
  text: string | null
  history: Revision[]
  busy: boolean
  problem: string
  onSave: (value: string) => Promise<boolean>
  onClose: () => void
}): React.JSX.Element {
  const [draft, setDraft] = useState(text ?? '')
  const [showHistory, setShowHistory] = useState(false)
  const [confirmReset, setConfirmReset] = useState(false)
  const reset = useRef<HTMLElement>(null)
  const editor = useRef<HTMLElement>(null)
  useFitTextArea(editor, draft, 12, 20)
  useEffect(() => {
    if (confirmReset) {
      reset.current?.scrollIntoView({ block: 'nearest' })
      // Leo's button is a shadow host, so its inner <button> is out of reach of querySelector;
      // the host delegates focus to it.
      reset.current?.querySelector<HTMLElement>('leo-button')?.focus()
    }
  }, [confirmReset])
  const saveAndClose = async (value: string) => { if (await onSave(value)) onClose() }
  return <Modal title="Memory" size="lg" onClose={onClose} className="memory-dialog"
    subtitle="Everything here is carried into every conversation this bot has in this folder."
    actions={<>
      <div className="modal-leading memory-tools">
        <Button kind="plain-faint" aria-expanded={showHistory} onClick={() => setShowHistory(!showHistory)} data-test="memory-history">
          {showHistory ? 'Hide history' : 'History'}
        </Button>
        <Button kind="plain-faint" isDisabled={busy || !text} onClick={() => setConfirmReset(true)}>Reset…</Button>
      </div>
      <Button kind="plain-faint" onClick={onClose}>Cancel</Button>
      <Button kind="filled" isDisabled={busy} onClick={() => void saveAndClose(draft)} data-test="memory-save">Save memory</Button>
    </>}>
    <div className="memory-body">
    {problem && <Alert type="error" size="small" role="alert">{problem}</Alert>}
    <TextArea ref={editor} autofocus aria-label="Edit memory" value={draft} minRows={12} maxRows={20} data-test="memory-editor"
      onInput={({ value }) => setDraft(value)}
      onChange={({ value }) => setDraft(value)} />
    {confirmReset && <Alert type="warning" size="small" className="memory-reset" ref={reset} hasActions>
      <span>Reset this bot’s saved memory? The current version stays in History. Conversations are kept.</span>
      <div slot="actions" className="memory-actions">
        <Button size="small" kind="filled" isDisabled={busy} onClick={() => void saveAndClose('')}>Reset saved memory</Button>
        <Button size="small" kind="plain-faint" onClick={() => setConfirmReset(false)}>Keep memory</Button>
      </div>
    </Alert>}
    {showHistory && <div className="memory-history">{history.length ? [...history].reverse().map((revision, index) => (
      <Collapse key={`${revision.at}-${index}`} className="flat-collapse memory-revision" isOpen={undefined}
        title={`${new Date(revision.at).toLocaleString()} · ${revision.source === 'user' ? 'Your edit' : 'Bot update'}`}>
        <pre>{revision.text || '(Empty memory)'}</pre>
        <Button size="small" kind="outline" onClick={() => { setDraft(revision.text); setShowHistory(false) }}>Review for restore</Button>
      </Collapse>
    )) : <p className="bot-note">History begins with the next change to this memory. Up to 30 versions are kept.</p>}</div>}
    </div>
  </Modal>
}
