import type { LogLevel } from './protocol'

/**
 * One hook, as the agent read it. `firesForNothing` is its answer about an entry naming a tool on a
 * moment that has no tool call, and is not worked out again here: what a hook is has one reader.
 */
export interface Hook { on: 'turn-started' | 'tool-finished' | 'turn-finished' | 'prompt-shown' | 'checkout-made' | 'compacted' | 'session-started' | 'session-ended'; tool: string | null; run: string[]; timeout: number | null; firesForNothing: boolean }
/** `entire` is false where the agent passed over part of the file, so composing it back from
 * `hooks` alone would drop what it did not read. */
export interface HooksDocument { path: string; text: string | null; entire: boolean; timeoutSeconds: TimeoutRange; hooks: Hook[] }
/** The whole numbers of seconds the agent accepts for a hook's `timeout`, as it reported them, and
 * the bound it holds an entry to on each moment when none is stated. The range and the bounds are the
 * agent's; a form that held its own copy would disagree with the reader the day one changed. */
export interface TimeoutRange { min: number; max: number; defaultFor: Record<Hook['on'], number> }
/** A refusal that only ever narrows: `value` is null where nothing named it, `path` the weakest file that did. */
export interface Refusal { value: boolean | null; path: string | null; managed: boolean }
/** A session spend limit, in the shape `session.limit` answers with. */
export interface SpendFigure { unit: 'tokens' | 'credits'; count: number }
/** What the settings in force say about the two refusing keys, the run limits and the session
 * spend limit. A null run limit is the agent's built-in figure. A null session limit is no limit,
 * and `path` is the file whose figure is in force. */
export interface Limits {
  readsStayInWorkspace: Refusal
  bypassUnreachable: Refusal
  unreadable: { name: string; path: string }[]
  run: { defaultSeconds: number | null; maxSeconds: number | null; maxOutput: number | null }
  /** Absent when an older agent built the report. */
  session?: { limit: SpendFigure | null; path: string | null }
}
/** The bridge resolves eligible layers and writes only the home preference. */
export interface SwarmPreference {
  enabled: boolean
  source: 'default' | 'home' | 'selected'
  writable: boolean
}
export interface AgentSettings {
  swarm?: SwarmPreference
  build: string; configured: boolean; problem: string | null; model: string | null
  brave: boolean; bedrock: boolean; providers: {
    name: string; credential: string
    /** The service key the account list names the provider by (`gateway:<id>`), which two providers do not share even when they share a name. */
    key: string
  }[]
  selected: string | null; layers: string[]; overrides: { name: string; path: string }[]
  /** Keys a project file named that the agent did not obey: ones it reads from the person's own files only, and ones a project file may only narrow. */
  ignored?: { name: string; path: string }[]
  /** Absent when an older agent built the report. */
  limits?: Limits
  /** The diagnostic log directory, which may hold no file yet, whether this process writes a log
   * there, and the level it writes at. A null directory is no state directory. Absent when an
   * older agent built the report, and `level` is absent when an agent from before DIAG-11 did. */
  logs?: { directory: string | null; writing: boolean; level?: LogLevel }
  managed: { path: string | null; keys: string[] }
  network: { roots: string[]; problem: string | null; trustsNothing: boolean; proxy: string | null; authenticated: boolean; unusableProxy: string | null; noProxy: string | null }
}

/** The position of the first hook whose `timeout` the agent would drop the entry for, or null. An
 * empty `timeout` is not sent, and so is not one. */
export function unusableTimeout(hooks: Hook[], range: TimeoutRange): number | null {
  const index = hooks.findIndex(({ timeout }) => timeout != null && !(Number.isInteger(timeout) && timeout >= range.min && timeout <= range.max))
  return index < 0 ? null : index
}

/** The file the agent will read back, composed from the entries an editor holds. */
export function composeHooks(hooks: Hook[]): string {
  const entries = hooks.map(({ on, tool, run, timeout }) => ({ on, ...(tool ? { tool } : {}), run, ...(timeout != null ? { timeout } : {}) }))
  return JSON.stringify({ hooks: entries }, null, 2) + '\n'
}
