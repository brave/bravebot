import { useEffect, useRef, useState } from 'react'
import { botFolders, type Bot } from '../../shared/bots'
import { listedFor, parseMemoryListing, type ListedMemory } from '../../shared/memory-listing'
import { projectLabel } from '../../shared/recents'
import { useFitTextArea } from '../hooks'
import { Dropdown, Input, TextArea } from '../nala'
import { AvatarEditor } from './AvatarEditor'
import { BotMemory } from './BotMemory'
import { BotServers } from './BotServers'
import type { BotFormValue } from './Bots'
import { ConfirmArchive } from './ConfirmArchive'
import { IconMenu } from './IconMenu'

/**
 * A bot's details in the right column: its face, its name and purpose, and its memory.
 *
 * Name and purpose are saved when a field is left. A field left empty goes back to what is stored. The
 * memory is the one kept in a folder this bot has worked in; its home folder first.
 *
 * `sessions` holds the handle of a conversation open in each folder. Where the chosen folder has
 * one, the panel asks that session's `memory.list` what the map says of the definition's memory
 * (MEMORY-12), and a memory the map withholds is not shown. With no session the memory is shown as
 * it was before the listing existed.
 */
export function BotDetails({ bot, sessions, onSave, onArchive }: {
  bot: Bot
  sessions: ReadonlyMap<string, string>
  onSave: (bot: BotFormValue) => Promise<boolean>
  onArchive: () => void
}): React.JSX.Element {
  const [name, setName] = useState(bot.name)
  const [purpose, setPurpose] = useState(bot.purpose)
  const [folder, setFolder] = useState(bot.home)
  const [archiving, setArchiving] = useState(false)
  // One field at a time, so saving one does not overwrite what is being typed in the other.
  useEffect(() => { setName(bot.name) }, [bot.slug, bot.name])
  useEffect(() => { setPurpose(bot.purpose) }, [bot.slug, bot.purpose])
  useEffect(() => { setFolder(bot.home) }, [bot.slug, bot.home])
  const folders = botFolders(bot)
  const purposeField = useRef<HTMLElement>(null)
  useFitTextArea(purposeField, purpose, 3, 8)
  const listed = useListedMemory(sessions.get(folder) ?? null, bot.definition)

  const commit = (next: { name?: string; purpose?: string }) => {
    const value = { name: (next.name ?? name).trim(), purpose: (next.purpose ?? purpose).trim() }
    // An emptied field is not saved, and shows what is stored again rather than a blank.
    if (!value.name) setName(bot.name)
    if (!value.purpose) setPurpose(bot.purpose)
    if (!value.name || !value.purpose) return
    // Only what changed is sent, so this save cannot put back a field another one is changing.
    const edit: BotFormValue = { slug: bot.slug }
    if (value.name !== bot.name) edit.name = value.name
    if (value.purpose !== bot.purpose) edit.purpose = value.purpose
    if (edit.name === undefined && edit.purpose === undefined) return
    void onSave(edit)
  }

  return (
    <div className="bot-details" data-test="bot-details">
      <div className="context-head">
        <div className="inspector-title">
          <strong>Bot details</strong>
          <IconMenu icon="more-vertical" label={`Actions for ${bot.name}`} tooltip={false} className="bot-details-more">
            <leo-menu-item onClick={() => setArchiving(true)}>
              <span className="menu-icon-row">Archive bot</span>
            </leo-menu-item>
          </IconMenu>
        </div>
      </div>
      <div className="bot-details-body">
        <AvatarEditor seed={bot.avatar} size={80} doing="open" className="bot-details-face"
          onCommit={(avatar) => void onSave({ slug: bot.slug, avatar })} />
        <div className="bot-field">
          <Input value={name} onInput={({ value }) => setName(value)} onChange={({ value }) => { setName(value); commit({ name: value }) }}>
            Bot name
          </Input>
        </div>
        <div className="bot-field">
          <TextArea ref={purposeField} value={purpose} minRows={3} maxRows={8} onInput={({ value }) => setPurpose(value)}
            onChange={({ value }) => { setPurpose(value); commit({ purpose: value }) }}>
            Purpose
          </TextArea>
        </div>
        <BotServers key={bot.slug} slug={bot.slug} />
        {folders.length > 1 && (
          <Dropdown value={folder} size="small" data-test="memory-folder"
            onChange={(detail) => { if (typeof detail.value === 'string' && folders.includes(detail.value)) setFolder(detail.value) }}>
            <span slot="label">Memory for</span>
            {folders.map((each) => (
              <leo-option key={each} value={each}>{each === bot.home ? 'No project' : projectLabel(each)}</leo-option>
            ))}
          </Dropdown>
        )}
        <BotMemory key={`${bot.slug}:${folder}`} slug={bot.slug} directory={folder} listed={listed} />
      </div>
      {archiving && (
        <ConfirmArchive kind="bot" name={bot.name} onCancel={() => setArchiving(false)}
          onConfirm={() => { setArchiving(false); onArchive() }} />
      )}
    </div>
  )
}

/**
 * What `session`'s `memory.list` says of `definition`'s memory: `'asking'` until it answers, then
 * the entry, or null when there is no session or definition, the call fails, or nothing is listed.
 */
function useListedMemory(session: string | null, definition: string | null): ListedMemory | null | 'asking' {
  const asked = session !== null && definition !== null
  const key = `${session}\n${definition}`
  const [answer, setAnswer] = useState<{ key: string; listed: ListedMemory | null } | null>(null)
  useEffect(() => {
    if (!asked) return
    let gone = false
    void window.bravebot.request<unknown>('memory.list', { session })
      .then((answer) => answer.error ? null : listedFor(parseMemoryListing(answer.ok), definition))
      .catch(() => null)
      .then((listed) => { if (!gone) setAnswer({ key, listed }) })
    return () => { gone = true }
  }, [asked, key, session, definition])
  if (!asked) return null
  return answer?.key === key ? answer.listed : 'asking'
}
