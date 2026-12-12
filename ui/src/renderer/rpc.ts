import { RequestFailed } from './rewind'
import * as t from './transcript'
import type { SessionRequests } from '../shared/protocol'

/** Raised for the one failure that needs its own screen rather than a line of text. */
export class Unconfigurable extends Error {}

/** Which method answers which question. See [`t.REPLY`], which is where they are written down. */
export const METHOD: Record<t.Asked, string> = t.REPLY

/** Throws what an answer that failed is, and returns for one that did not. */
function unwrap(answer: { error?: { code: string; message: string } | null }): void {
  if (!answer.error) return
  // `config` is `Config::from_env` failing, which for a packaged app or one launched from a checkout
  // means the credentials were not baked in at compile time. It is not recoverable
  // from here and needs saying properly.
  if (answer.error.code === 'config') throw new Unconfigurable(answer.error.message)
  throw new RequestFailed(answer.error.code, answer.error.message)
}

export async function call<T>(method: string, params?: Record<string, unknown>): Promise<T> {
  const answer = await window.bravebot.request<T>(method, params)
  unwrap(answer)
  return answer.ok as T
}

/**
 * [`call`] for a method `SessionRequests` lists: the parameters are checked against that method's
 * declaration, and the answer is the one it names. The request sent is the same as `call`'s.
 */
export function callSession<M extends keyof SessionRequests>(
  method: M,
  params: SessionRequests[M]['params'],
): Promise<SessionRequests[M]['answer']> {
  return call<SessionRequests[M]['answer']>(method, params as unknown as Record<string, unknown>)
}

/**
 * Send a turn as a bot.
 *
 * The same failure handling as [`call`], over a different channel — and a different channel
 * because this is the one kind of turn that carries files. See `bravebot:bots:send`.
 */
export async function callBot(request: {
  session: string
  slug: string
  prompt: string
  shown?: string
  grounded: boolean
  model: string | null
  attachments?: string[]
  drops?: string[]
  pastes?: string[]
}): Promise<void> {
  unwrap(await window.bravebot.sendBotTurn(request))
}

/** One turn addressed to a bot a person picked in the composer. See `bravebot:bots:summon`. */
export async function callSummon(request: {
  session: string
  slug: string
  prompt: string
  shown?: string
  model?: string | null
  attachments?: string[]
  drops?: string[]
  pastes?: string[]
}): Promise<void> {
  unwrap(await window.bravebot.summonBot(request))
}

/** One turn addressed to a definition a person picked in the composer. See `bravebot:definitions:address`. */
export async function callAddress(request: {
  session: string
  name: string
  prompt: string
  shown?: string
  model?: string | null
  attachments?: string[]
  drops?: string[]
  pastes?: string[]
}): Promise<void> {
  unwrap(await window.bravebot.addressDefinition(request))
}
