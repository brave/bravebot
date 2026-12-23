import { randomUUID } from 'node:crypto'
import { type Bot } from '../shared/bots'
import { type Answer } from './summon-turn'
import { carryStillOwed, definitionForTurn, worksIn } from './bots'

export interface BotTurnCarry {
  attachments?: unknown
  drops?: unknown
  pastes?: unknown
}

export interface BotTurnServices {
  request: ((method: string, params: Record<string, unknown>) => Promise<unknown>) | null
  folderOf(session: string): string | undefined
  adopt(session: string, slug: string): void
  noteCarry(session: string): void
  carry(session: string, params: Record<string, unknown>, staged: BotTurnCarry): Record<string, unknown>
  failure(error: unknown): { code: string; message: string }
}

/**
 * Send a turn as a bot, which is the only path that may name a file.
 *
 * `turn.send` takes two lists of paths and admits both to the planner as trusted context, so where
 * those paths come from is the whole security story of this feature. A window that could name one
 * would be a window that could have the planner read anything on the machine. The caller hands over
 * a bot. It does not hand over a path.
 *
 * The definition a turn is addressed to is the row's. A window does not name it.
 *
 * `composed` says this process wrote the prompt rather than a person typing it, and is the whole
 * of what makes a reopened transcript draw it as house-keeping. It is a tag on the record and not
 * a word in the prompt, so nothing a person can type into the composer can earn that row.
 */
export async function sendBotTurn(
  services: BotTurnServices,
  session: string,
  held: Bot,
  prompt: string,
  options: {
    recall?: boolean
    model?: string | null
    attachments?: unknown
    composed?: 'consolidation'
    staged?: { drops?: unknown; pastes?: unknown }
    shown?: unknown
  },
): Promise<Answer> {
  const { recall = true, model, attachments, composed, staged, shown } = options
  if (!services.request) return { error: { code: 'no_bridge', message: 'the agent is not running' } }

  // The folder the agent confirmed this session runs in, never one the window named.
  const folder = services.folderOf(session)
  let allowed = false
  try {
    allowed = await worksIn(held, folder)
  } catch (error) {
    return { error: { code: 'internal', message: String(error) } }
  }
  if (folder === undefined || !allowed) {
    return { error: { code: 'not_this_bots_folder', message: `${held.name} has not been given this folder` } }
  }

  // A bot that already has a definition is sent as it is. Asking the module again would take the
  // lock and, if that wait failed, refuse the turn as a migration that this bot does not need.
  let owes = false
  if (held.definition === null) {
    // A bot made before definitions is given one first, and its old memory is recorded as untrusted
    // (MEMORY-11). The carry-over is the answer from before that.
    try {
      owes = await carryStillOwed(held.slug, folder)
    } catch (error) {
      return { error: { code: 'internal', message: String(error) } }
    }
    try {
      held = await definitionForTurn(held.slug)
    } catch (error) {
      return { error: { code: 'no_definition', message: `${held.name} could not be given a definition: ${String(error)}` } }
    }
  }
  services.adopt(session, held.slug)
  if (owes) services.noteCarry(session)

  // Each call is one send, and the agent requires a new id for each (RPCVIEW-10).
  const params: Record<string, unknown> = { session, prompt, messageId: randomUUID() }
  // `recall` is left off entirely in the ordinary case rather than sent as `true`. The agent
  // defaults it that way, and a parameter that only ever appears when it is doing something is a
  // parameter somebody reading the wire can see the point of.
  if (!recall) params.recall = recall
  // Left off entirely for the ordinary case, for the same reason `recall` is: a person typed it,
  // and the agent's default for an absent tag says exactly that.
  if (composed) params.composed = composed
  // The line as the window's box showed it, where the bridge reads the `@` names (NAME-12). It can
  // only narrow them: the bridge keeps no name the prompt does not also give.
  if (typeof shown === 'string') params.shown = shown
  const selectedModel = held.model ?? model
  if (selectedModel !== undefined) params.model = selectedModel
  params.definition = held.definition

  try {
    const carried = services.carry(session, params, { attachments, drops: staged?.drops, pastes: staged?.pastes })
    return { ok: await services.request('turn.send', carried) }
  } catch (error) {
    return { error: services.failure(error) }
  }
}
