import { useState } from 'react'
import { Modal } from './Modal'
import { Button, Input } from '../nala'

/**
 * A new name for a conversation, as `/rename` gives one in the terminal (CMD's mid-turn table).
 * The field starts with the name the conversation has. A rename typed while a turn runs is written
 * when that turn saves, and the dialog says so.
 */
export function RenameDialog({ title, running, onCancel, onRename }: {
  /** The conversation's name as the sidebar shows it. */
  title: string
  /** A turn is running in the chat, so the name is written when it ends. */
  running: boolean
  onCancel: () => void
  /** Resolves true when the dialog can close. */
  onRename: (name: string) => Promise<boolean>
}): React.JSX.Element {
  const [name, setName] = useState(title)
  const [busy, setBusy] = useState(false)
  const blocked = busy || !name.trim()
  const rename = async () => {
    if (blocked) return
    setBusy(true)
    const done = await onRename(name)
    setBusy(false)
    if (done) onCancel()
  }
  const onKeyDown = ({ innerEvent }: { innerEvent: Event }) => {
    if ((innerEvent as KeyboardEvent).key !== 'Enter') return
    innerEvent.preventDefault()
    void rename()
  }
  return (
    <Modal title="Rename conversation" size="sm" compact className="rename-dialog"
      subtitle={running ? 'A turn is running. The new name is written when it ends.' : undefined}
      onClose={busy ? undefined : onCancel} actions={<>
        <Button kind="plain-faint" size="small" isDisabled={busy} onClick={onCancel} data-test="rename-cancel">
          Cancel
        </Button>
        <Button kind="filled" size="small" isDisabled={blocked} onClick={() => void rename()} data-test="rename-confirm">
          Rename
        </Button>
      </>}>
      <Input autofocus value={name} data-test="rename-name"
        onInput={({ value }) => setName(value)} onKeyDown={onKeyDown}>
        Name
      </Input>
    </Modal>
  )
}
