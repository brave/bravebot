/** What `agent.info` answers that the window reads: the same fields the `agent.ready` event carries. */
export interface AgentInfo {
  build?: unknown
  configured?: boolean
}

/**
 * Take what the window needs from an `agent.info` answer.
 *
 * `agent.ready` is sent once, when the agent starts. The main process starts the agent for its first
 * bots read before the page is loaded, so in a packaged app the event is sent to a window with no
 * listener and the page never hears it. The page asks `agent.info` at start, and that answer carries
 * the same build, so the build is taken from it as well. An answer with no build string leaves the
 * build the event set.
 */
export function takeAgentInfo(
  info: AgentInfo,
  setBuild: (build: string) => void,
  setBackendReady: (configured: boolean | null) => void,
): void {
  if (typeof info.build === 'string' && info.build !== '') setBuild(info.build)
  setBackendReady(info.configured ?? null)
}
