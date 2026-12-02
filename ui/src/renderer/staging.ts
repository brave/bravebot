/**
 * What the composer has staged beside its draft, and the markers that stand for it in the text.
 *
 * The terminal's model (`Session::drop_files`, `attachments_named`): each staged thing gets a
 * numbered marker written at the caret, `[Image #1]`, and the draft is the only record of what the
 * person still wants. What is sent is what the draft still names, so deleting a marker takes its
 * file off and undoing the delete puts it back (DROP-6). Staged entries are never pruned while the
 * draft is edited, only when it is sent.
 *
 * One counter numbers everything staged in a composer, so no two markers share a number and a
 * number is never reused. A pasted picture is numbered from the same counter, as the terminal's
 * `attachments_made` numbers both (PASTE-6).
 */

import type { DropOutcome, DroppedFile } from '../shared/drops'
import { FOLDED_TEXT_MAX, type PastedPicture, type PastedText } from '../shared/pastes'
import { summonMarker } from '../shared/summons'
import { btwQuestion, isRecap } from '../shared/aside'
import { goalArgument } from '../shared/goal'
import { scheduleArgument } from '../shared/schedule'
import { writeReferenceWord } from '../shared/mentions'
import { afterArgument, loopArgument, type LoopKind } from '../shared/loop'

/** A bot picked from the `@` list for one message (MEMORY-14). */
export interface SummonedBot {
  slug: string
  name: string
  avatar: string
}

/** A definition picked from the `@` list to address one message to (ADDRESS-2). */
export interface AddressedDefinition {
  name: string
  description: string | null
  /** The `[@name]` the pick is written as, from the bridge's row. */
  marker: string
}

/** One staged thing and the marker that stands for it. */
export type Staged =
  | { marker: string; via: 'drop'; file: DroppedFile }
  | { marker: string; via: 'paste'; picture: PastedPicture }
  | { marker: string; via: 'summon'; bot: SummonedBot }
  | { marker: string; via: 'address'; definition: AddressedDefinition }
  | { marker: string; via: 'text'; pasted: PastedText }

export interface Staging {
  /** How many markers this composer has ever written. */
  made: number
  staged: Staged[]
}

export const EMPTY_STAGING: Staging = { made: 0, staged: [] }

/** What a drop did to the composer: the new draft, where the caret goes, and what to tell. */
export interface StagedDrop {
  staging: Staging
  draft: string
  caret: number
  skipped: Extract<DropOutcome, { kind: 'skipped' }>[]
}

/**
 * Write a drop into `draft` at `caret`: a marker for each file taken and the path for each type
 * nothing takes, in the order they were dropped, separated by spaces and followed by one so what
 * is typed next does not run into the last marker.
 */
export function stageDrop(staging: Staging, outcomes: DropOutcome[], draft: string, caret: number): StagedDrop {
  let made = staging.made
  const staged = [...staging.staged]
  const written: string[] = []
  const skipped: StagedDrop['skipped'] = []
  for (const outcome of outcomes) {
    if (outcome.kind === 'skipped') {
      skipped.push(outcome)
    } else if (outcome.kind === 'named') {
      written.push(outcome.text)
    } else {
      made += 1
      const marker = `[${outcome.file.noun} #${made}]`
      staged.push({ marker, via: 'drop', file: outcome.file })
      written.push(marker)
    }
  }
  if (written.length === 0) return { staging, draft, caret, skipped }
  return { staging: { made, staged }, ...writtenAt(draft, caret, written), skipped }
}

/** What a paste did to the composer: the new draft and where the caret goes. */
export type StagedPaste = Omit<StagedDrop, 'skipped'>

/** Write a pasted picture's marker into `draft` at `caret`, numbered from the counter drops share. */
export function stagePaste(staging: Staging, picture: PastedPicture, draft: string, caret: number): StagedPaste {
  const made = staging.made + 1
  const marker = `[${picture.noun} #${made}]`
  return { staging: { made, staged: [...staging.staged, { marker, via: 'paste', picture }] }, ...writtenAt(draft, caret, [marker]) }
}

/**
 * How many newlines a paste needs before it folds, the terminal's `FOLD_AT_NEWLINES`. Two read fine
 * in the box; the third is where a paste starts taking the screen.
 */
export const FOLD_AT_NEWLINES = 3

/**
 * How many lines `text` is, as a person reading it would count them, a port of the terminal's
 * `lines_in`: a trailing newline ends the last line rather than starting another.
 */
export function linesIn(text: string): number {
  const newlines = text.split('\n').length - 1
  return text.endsWith('\n') ? newlines : newlines + 1
}

/** The marker for a folded paste, the English form of `paste-folded` in `en-US.ftl`. */
export function foldedMarker(number: number, lines: number): string {
  return `[Pasted text #${number} +${lines} ${lines === 1 ? 'line' : 'lines'}]`
}

/**
 * Fold a pasted `text` behind a marker written at `caret`, numbered from the counter drops and
 * pictures share. A selection from `caret` to `end` is replaced by the marker, as the browser's own
 * paste replaces it. Line endings are normalised first, as the terminal's `normalised` does. `null`
 * for a paste below the threshold, or longer than `FOLDED_TEXT_MAX`, which the browser inserts.
 */
export function stageText(staging: Staging, text: string, draft: string, caret: number, end = caret): StagedPaste | null {
  const normal = text.replace(/\r\n/g, '\n').replace(/\r/g, '\n')
  if (normal.split('\n').length - 1 < FOLD_AT_NEWLINES || normal.length > FOLDED_TEXT_MAX) return null
  const made = staging.made + 1
  const lines = linesIn(normal)
  const marker = foldedMarker(made, lines)
  const pasted: PastedText = { marker, text: normal, number: made, lines }
  const start = Math.max(0, Math.min(caret, end, draft.length))
  const stop = Math.max(start, Math.min(Math.max(caret, end), draft.length))
  const kept = draft.slice(0, start) + draft.slice(stop)
  return { staging: { made, staged: [...staging.staged, { marker, via: 'text', pasted }] }, ...writtenAt(kept, start, [marker]) }
}

/**
 * `draft` with every folded paste's marker put back to its words. Every copy of a marker, as the
 * terminal's `Session::unfolded`: a marker copied twice means the words twice, and a deleted one
 * drops them.
 */
export function unfolded(staging: Staging | undefined, draft: string): string {
  let words = draft
  for (const item of staging?.staged ?? []) {
    if (item.via === 'text') words = words.split(item.marker).join(item.pasted.text)
  }
  return words
}

/**
 * `words` with each folded paste in `staged` put back behind its marker: the line as the box showed
 * it, which is where the `@` names are read (NAME-12). The words a person pasted name no file, so
 * an `@` in them is not surveyed and vouches for nothing. A paste at either end of the line lost its
 * outer whitespace when the line was trimmed, so its trimmed words are folded too.
 */
export function folded(staged: Staged[], words: string): string {
  let line = words
  for (const item of staged) {
    if (item.via !== 'text') continue
    const text = item.pasted.text
    for (const spelling of [text, text.trimEnd(), text.trimStart(), text.trim()]) {
      if (spelling) line = line.split(spelling).join(item.marker)
    }
  }
  return line
}

/** The folded paste whose marker spans `caret`, from its start to its end, or null. */
export function markerAt(staging: Staging | undefined, draft: string, caret: number): Extract<Staged, { via: 'text' }> | null {
  for (const item of staging?.staged ?? []) {
    if (item.via !== 'text') continue
    for (let at = draft.indexOf(item.marker); at !== -1; at = draft.indexOf(item.marker, at + 1)) {
      if (caret >= at && caret <= at + item.marker.length) return item
    }
  }
  return null
}

/**
 * What a draft carries when it leaves the composer, by send, queue, interject, `/btw` or
 * `/schedule`: what it still names, found on the folded draft, and its words with every folded
 * paste put back (PASTE-1).
 */
export function leaving(staging: Staging | undefined, draft: string): { words: string; staged: Staged[] } {
  return { words: unfolded(staging, draft).trim(), staged: named(staging, draft) }
}

/**
 * Where a draft goes when it leaves the composer, and what it carries there: a `/schedule`,
 * `/goal` or `/loop` argument, a `/btw` or `/recap` question, or a prompt to send, queue or put into the turn. Each is
 * read from the words, with every folded paste put back, so no exit carries a marker (PASTE-1).
 * `line` is the words, which is also what goes back into the composer when the exit fails.
 */
export type Exit =
  | { to: 'schedule'; argument: string; line: string; staged: Staged[] }
  | { to: 'loop'; kind: LoopKind; argument: string; line: string; staged: Staged[] }
  | { to: 'aside'; kind: 'btw' | 'recap'; question: string; line: string; staged: Staged[] }
  | { to: 'goal'; argument: string; line: string; staged: Staged[] }
  | { to: 'prompt'; line: string; staged: Staged[] }

/** The exit `draft` takes, or null for a blank draft. */
export function exitOf(staging: Staging | undefined, draft: string): Exit | null {
  const { words: line, staged } = leaving(staging, draft)
  if (!line) return null
  const argument = scheduleArgument(line)
  if (argument !== null) return { to: 'schedule', argument, line, staged }
  const condition = goalArgument(line)
  if (condition !== null) return { to: 'goal', argument: condition, line, staged }
  const repeated = loopArgument(line)
  if (repeated !== null) return { to: 'loop', kind: 'loop', argument: repeated, line, staged }
  const later = afterArgument(line)
  if (later !== null) return { to: 'loop', kind: 'after', argument: later, line, staged }
  const question = btwQuestion(line)
  if (question !== null) return { to: 'aside', kind: 'btw', question, line, staged }
  if (isRecap(line)) return { to: 'aside', kind: 'recap', question: '', line, staged }
  return { to: 'prompt', line, staged }
}

/**
 * Write pasted `text`, already cleaned by the bridge (PASTE-10), over the selection from `start` to
 * `end`, with the caret after it. Empty text leaves the draft as it was, selection and all, as the
 * terminal writes nothing for a paste of nothing but hidden characters.
 */
export function pasteText(draft: string, start: number, end: number, text: string): { draft: string; caret: number } {
  const from = Math.max(0, Math.min(start, end, draft.length))
  const to = Math.max(from, Math.min(Math.max(start, end), draft.length))
  if (text.length === 0) return { draft, caret: to }
  return { draft: draft.slice(0, from) + text + draft.slice(to), caret: from + text.length }
}

function writtenAt(draft: string, caret: number, written: string[]): { draft: string; caret: number } {
  const at = Math.max(0, Math.min(caret, draft.length))
  const before = draft.slice(0, at)
  const lead = before.length > 0 && !/\s$/.test(before) ? ' ' : ''
  const text = `${lead}${written.join(' ')} `
  return { draft: before + text + draft.slice(at), caret: at + text.length }
}

/**
 * The half-typed `word` before `caret` replaced by `item`'s marker, with the text after the caret
 * kept and a space between the marker and it (`writeReferenceWord`, the terminal's rule). A message
 * summons one bot or is addressed to one definition, so a bot or definition picked before is taken
 * off, marker and all, wherever its marker is in the draft: before the word or after the caret.
 * `null` where the text before the caret does not end in `word`, as `acceptMention` leaves such a
 * draft alone.
 */
function picked(staging: Staging, item: Extract<Staged, { via: 'summon' | 'address' }>, draft: string, caret: number, word: string | null): StagedPaste | null {
  const at = Math.max(0, Math.min(caret, draft.length))
  const head = draft.slice(0, at)
  if (word === null || !word.startsWith('@') || !head.endsWith(word)) return null
  let kept = head.slice(0, head.length - word.length)
  let tail = draft.slice(at)
  const staged = staging.staged.filter((old) => {
    if (old.via !== 'summon' && old.via !== 'address') return true
    kept = withoutMarker(kept, old.marker)
    tail = withoutMarker(tail, old.marker)
    return false
  })
  return { staging: { made: staging.made, staged: [...staged, item] }, ...writeReferenceWord(`${kept}${item.marker}`, tail, true) }
}

/**
 * Summon `bot` for the message: the half-typed `word` before `caret` becomes the bot's marker, and
 * any bot or definition picked before is taken off.
 */
export function stageSummon(staging: Staging, bot: SummonedBot, draft: string, caret: number, word: string | null): StagedPaste | null {
  return picked(staging, { marker: summonMarker(bot.name, bot.slug), via: 'summon', bot }, draft, caret, word)
}

/**
 * Address the message to `definition` (ADDRESS-2): the half-typed `word` before `caret` becomes the
 * definition's marker, which is never an `@` name, and any bot or definition picked before is taken
 * off.
 */
export function stageDefinition(staging: Staging, definition: AddressedDefinition, draft: string, caret: number, word: string | null): StagedPaste | null {
  return picked(staging, { marker: definition.marker, via: 'address', definition }, draft, caret, word)
}

/** The bot a send summons, if its draft still names one. */
export function summonOf(items: Staged[]): SummonedBot | null {
  for (const item of items) if (item.via === 'summon') return item.bot
  return null
}

/** The definition a send is addressed to, if its draft still names one. */
export function addressOf(items: Staged[]): AddressedDefinition | null {
  for (const item of items) if (item.via === 'address') return item.definition
  return null
}

/** The grants a send names, split the way the main process takes them: `drops` and `pastes`. */
export function grantsOf(items: Staged[]): { drops: string[]; pastes: string[] } {
  return {
    drops: items.flatMap((item) => item.via === 'drop' ? [item.file.id] : []),
    pastes: items.flatMap((item) => item.via === 'paste' ? [item.picture.id] : []),
  }
}

/** What `text` still names, in the order it was staged. */
export function named(staging: Staging | undefined, text: string): Staged[] {
  return (staging?.staged ?? []).filter((item) => text.includes(item.marker))
}

/** The draft with `marker` taken out, along with the one space written after it. */
export function withoutMarker(draft: string, marker: string): string {
  return draft.split(`${marker} `).join('').split(marker).join('')
}

/** After a send: nothing staged, and the counter where it was so no number comes round again. */
export function sent(staging: Staging | undefined): Staging {
  return { made: staging?.made ?? 0, staged: [] }
}

/** The folded pastes `draft` still names, as they are saved with it. */
export function foldedIn(staging: Staging | undefined, draft: string): PastedText[] {
  return named(staging, draft).flatMap((item) => item.via === 'text' ? [item.pasted] : [])
}

/**
 * `staging` with folded pastes saved with a draft staged again, and the counter raised above their
 * numbers so the next marker does not repeat one. A marker already staged is left as it is.
 */
export function restaged(staging: Staging | undefined, folded: PastedText[] | undefined): Staging {
  const base = staging ?? EMPTY_STAGING
  const have = new Set(base.staged.map((item) => item.marker))
  const added = (folded ?? []).filter((pasted) => !have.has(pasted.marker))
  if (added.length === 0) return base
  return {
    made: Math.max(base.made, ...added.map((pasted) => pasted.number)),
    staged: [...base.staged, ...added.map((pasted) => ({ marker: pasted.marker, via: 'text' as const, pasted }))],
  }
}
