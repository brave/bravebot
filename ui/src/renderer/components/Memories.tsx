import { useEffect, useState } from 'react'
import { Modal } from './Modal'
import { Alert, Button, Icon } from '../nala'
import { IconButton } from './IconButton'
import { FittedPath } from './FittedPath'
import { Skeleton } from './Skeleton'
import { useDelayedFlag } from '../hooks'
import { leftSentence, listingProblem, parseMemoryListing, standingSentence, type MemoryListing } from '../../shared/memory-listing'

/**
 * Each definition's memory path and what the map says of it, as `/memory` lists them in the
 * terminal (MEMORY-12). The bridge reads no memory file to answer, and nothing here opens, links to
 * or previews one.
 */
export function Memories({ session, onClose }: { session: string; onClose: () => void }): React.JSX.Element {
  const [listing, setListing] = useState<MemoryListing | null>(null)
  const [problem, setProblem] = useState('')
  const [busy, setBusy] = useState(false)
  const loading = busy && listing === null
  const showLoading = useDelayedFlag(loading)
  // `live` is false once the answer is for a session no longer shown, so it changes nothing (UI-007).
  const load = async (live: () => boolean) => {
    setBusy(true); setProblem('')
    try {
      const answer = await window.bravebot.request<unknown>('memory.list', { session })
      if (!live()) return
      if (answer.error) setProblem(listingProblem(answer.error.code))
      else {
        const parsed = parseMemoryListing(answer.ok)
        if (parsed) setListing(parsed)
        else setProblem(listingProblem(null))
      }
    } catch { if (live()) setProblem(listingProblem(undefined)) }
    finally { if (live()) setBusy(false) }
  }
  useEffect(() => {
    let live = true
    setListing(null)
    void load(() => live)
    return () => { live = false }
  }, [session])
  const left = listing ? leftSentence(listing.left) : null
  return <Modal title="Memories" size="md" list onClose={onClose}
    subtitle="Whether the next turn reads each definition's memory."
    headerAction={<IconButton icon="refresh" label="Refresh" tooltip={busy ? 'Loading…' : 'Refresh memories'} disabled={busy}
      onClick={() => void load(() => true)} data-test="memories-refresh" />}
    actions={<Button kind="filled" onClick={onClose} data-test="memories-done">Done</Button>}>
    {problem && <Alert type="error" data-test="memories-error">{problem}</Alert>}
    {loading && <Skeleton label="Loading memories…" mark count={3} delayed={!showLoading} className="memories-loading" data-test="memories-loading" />}
    {listing && listing.memories.length > 0 && <ul className="grant-list" data-test="memories-list">
      {listing.memories.map((entry) => {
        const withheld = entry.standing === 'withheld'
        return <li className={withheld ? 'grant-row memory-row withheld' : 'grant-row memory-row'} key={`${entry.name}\0${entry.path}`}
          data-test="memory-row" data-standing={entry.standing}>
          <Icon name={withheld ? 'warning-triangle-outline' : 'file-text'} />
          <div className="grant-text">
            <span className="memory-name">{entry.name}</span>
            <FittedPath path={entry.path} />
            <span className="memory-standing" data-test="memory-standing">{standingSentence(entry)}</span>
          </div>
        </li>
      })}
    </ul>}
    {listing && listing.memories.length === 0 && <p className="grant-empty" data-test="memories-none"><Icon name="file-text" />No definition keeps a memory.</p>}
    {left && <p className="memory-left" data-test="memories-left"><Icon name="info-outline" /><span>{left}</span></p>}
  </Modal>
}
