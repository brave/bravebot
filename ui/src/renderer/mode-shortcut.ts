import type { PermissionMode, SessionModeAnswer } from '../shared/protocol'
import { RequestFailed } from './rewind'

/** The modes an older bridge accepts from a window, in the order its shortcut walked them. Such a bridge takes no `next`. */
const OLDER_BRIDGE_ORDER: readonly PermissionMode[] = ['ask', 'acceptEdits', 'plan', 'auto']

/**
 * What the mode shortcut asks for: `next`, so the bridge owns the order and puts bypass in it only where the
 * session can reach it (MODE-11). An older bridge refuses `next` as a bad request, and is then asked for the
 * mode after `current` among the four it accepts, so the shortcut still changes the mode against it.
 */
export async function askNextMode(
  ask: (mode: PermissionMode | 'next') => Promise<SessionModeAnswer>,
  current: PermissionMode,
): Promise<SessionModeAnswer> {
  try {
    return await ask('next')
  } catch (error) {
    if (!(error instanceof RequestFailed) || error.code !== 'bad_request') throw error
    const at = OLDER_BRIDGE_ORDER.indexOf(current)
    return ask(OLDER_BRIDGE_ORDER[(at + 1) % OLDER_BRIDGE_ORDER.length]!)
  }
}
