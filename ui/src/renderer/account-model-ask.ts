import type { ModelOption, StartOnAnswer } from '../shared/protocol'

/** What `shouldAsk` reads of a conversation. */
export interface AskedConversation {
  handle: string
  /**
   * What a decline is recorded and looked up under: the conversation's own keys (its saved record,
   * and its draft before it had one), which outlive the bridge's handle when it is closed and
   * opened again. The handle where none is given.
   */
  keys?: readonly string[]
  bot: { slug: string } | null
  running: boolean
  modelPicked?: boolean
  /** The trust question while it is out, the rules question and the folder question after it. */
  askingTrust?: string | null
  rulesQuestion?: unknown
  folderQuestion?: unknown
  sharedSkillsQuestion?: unknown
}

/**
 * Whether to ask the bridge (`models.startOn`) which of the stored accounts' models a conversation
 * uses. Never for a bot's conversation, whose model the bot names; never while a turn runs; never
 * while the conversation's trust, rules or folder question is out, which is asked first; never
 * where the person picked a model; and never for a conversation the person already declined to
 * pick for since the accounts last changed.
 */
export function shouldAsk(live: AskedConversation | null | undefined, declined: ReadonlySet<string>): boolean {
  if (!live) return false
  if (live.bot) return false
  if (live.running) return false
  if (live.askingTrust || live.rulesQuestion || live.folderQuestion || live.sharedSkillsQuestion) return false
  if (live.modelPicked) return false
  return !declinedKeys(live).some((key) => declined.has(key))
}

/** What a conversation's decline is recorded under: its keys, or its handle where it has none. */
export function declinedKeys(live: AskedConversation): readonly string[] {
  return live.keys?.length ? live.keys : [live.handle]
}

/**
 * The conversations the person answered "Not now" for, kept only while the accounts stay as they
 * were. A new sign-in changes `revision`, and every conversation is asked again, as a new start of
 * the terminal is.
 */
export class Declined {
  private revision: number
  private keys = new Set<string>()

  constructor(revision: number) {
    this.revision = revision
  }

  /** The keys declined under `revision`; an earlier revision's are forgotten. */
  at(revision: number): ReadonlySet<string> {
    if (revision !== this.revision) {
      this.revision = revision
      this.keys = new Set()
    }
    return this.keys
  }

  add(revision: number, keys: string | readonly string[]): void {
    this.at(revision)
    for (const key of typeof keys === 'string' ? [keys] : keys) this.keys.add(key)
  }
}

/**
 * The questions still out, one per conversation's handle, so a reply for one conversation does not
 * replace another's that the person has not answered yet.
 */
export type Asks<T> = Readonly<Record<string, T>>

/** `asks` with `handle`'s question set to `ask`, or dropped where `ask` is `null`. */
export function withAsk<T>(asks: Asks<T>, handle: string, ask: T | null): Asks<T> {
  if (ask !== null) return { ...asks, [handle]: ask }
  if (!(handle in asks)) return asks
  const { [handle]: _dropped, ...rest } = asks
  return rest
}

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const isStrings = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === 'string')

const isCommands = (value: unknown): value is (string | null)[] =>
  Array.isArray(value) && value.every((item) => item === null || typeof item === 'string')

function parseRow(value: unknown): ModelOption | null {
  if (!isObject(value)) return null
  const { id, name, provider, providerKey, readsEffort, premium, contextWindow, capabilities } = value
  if (typeof id !== 'string' || !id || typeof name !== 'string' || typeof provider !== 'string') return null
  if (typeof providerKey !== 'string' || typeof readsEffort !== 'boolean' || typeof premium !== 'boolean') return null
  if (contextWindow !== null && typeof contextWindow !== 'number') return null
  if (capabilities !== undefined && !isStrings(capabilities)) return null
  return { id, name, provider, providerKey, readsEffort, premium, contextWindow, ...(capabilities ? { capabilities } : {}) }
}

/**
 * The bridge's answer to `models.startOn`, or `null` where it is not one. An answer that asks has
 * a heading and at least one row, and every row has the shape `models.list` gives.
 */
export function parseStartOn(answer: unknown): StartOnAnswer | null {
  if (!isObject(answer) || typeof answer.asks !== 'boolean') return null
  const warnings = answer.warnings ?? []
  if (!isStrings(warnings)) return null
  const commands = answer.warningCommands
  if (commands !== undefined && !isCommands(commands)) return null
  const warningCommands = commands ? { warningCommands: commands } : {}
  if (!answer.asks) return { asks: false, warnings, ...warningCommands }
  if (typeof answer.heading !== 'string' || !answer.heading) return null
  if (!Array.isArray(answer.rows) || answer.rows.length === 0) return null
  const rows: ModelOption[] = []
  for (const value of answer.rows) {
    const row = parseRow(value)
    if (!row) return null
    rows.push(row)
  }
  return { asks: true, heading: answer.heading, rows, warnings, ...warningCommands }
}
