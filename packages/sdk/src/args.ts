import { ArgumentError } from './errors.js'
import type { CommonOptions, SessionOptions } from './types.js'

/**
 * Every option the library accepts, by the flag it becomes (or, for those that are not flags,
 * the way the process is started). Anything else is refused, so a caller cannot reach a flag that
 * lowers a permission, vouches for a path or writes the trust map by passing it under another name.
 */
export const FLAG_OPTIONS = {
  model: '--model',
  effort: '--effort',
  outputSchema: '--output-schema',
  answerShapes: '--answer-shape',
  maxRounds: '--max-rounds',
  maxTokens: '--max-tokens',
  tools: '--tools',
  noShell: '--no-shell',
  systemPrompt: '--system-prompt',
  incognito: '--incognito',
  resume: '--resume',
} as const

/** Options that start or watch the process and become no flag. */
export const PROCESS_OPTIONS = ['command', 'cwd', 'env', 'signal', 'onStderr', 'onEvent'] as const

/** Options that only a session takes. `trustInputLines` is a flag, and the other two are callbacks. */
export const SESSION_ONLY_OPTIONS = ['trustInputLines', 'onQuestion', 'onError'] as const

export const RUN_OPTION_NAMES: readonly string[] = [...Object.keys(FLAG_OPTIONS), ...PROCESS_OPTIONS].sort()
export const SESSION_OPTION_NAMES: readonly string[] = [...RUN_OPTION_NAMES, ...SESSION_ONLY_OPTIONS].sort()

function text(name: string, value: unknown): string {
  if (typeof value !== 'string' || value.trim() === '') throw new ArgumentError(`${name} must be a non-empty string`)
  // The command line reads a word that starts with `-` as a flag, so it is refused here, before
  // any process is started, rather than being turned into a different command.
  if (value.startsWith('-')) throw new ArgumentError(`${name} must not start with "-"`)
  return value
}

function count(name: string, value: unknown): string {
  if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < 1) {
    throw new ArgumentError(`${name} must be a positive integer`)
  }
  return String(value)
}

function refuseUnknown(options: object, allowed: readonly string[]): void {
  for (const name of Object.keys(options)) {
    if (!allowed.includes(name)) throw new ArgumentError(`${name} is not an option of this library`)
  }
}

/**
 * The working directory and the command are no flags, but they are option values like the others:
 * one that is not a non-empty string, or that starts with `-`, is refused before any process is
 * started.
 */
function checkProcessOptions(options: CommonOptions): void {
  if (options.cwd !== undefined) text('cwd', options.cwd)
  if (options.command !== undefined) text('command', options.command)
}

function flagsOf(options: CommonOptions): string[] {
  checkProcessOptions(options)
  const flags: string[] = []
  if (options.model !== undefined) flags.push('--model', text('model', options.model))
  if (options.effort !== undefined) flags.push('--effort', text('effort', options.effort))
  if (options.outputSchema !== undefined) flags.push('--output-schema', text('outputSchema', options.outputSchema))
  if (options.answerShapes !== undefined) {
    const shapes: unknown = options.answerShapes
    if (typeof shapes !== 'object' || shapes === null || Array.isArray(shapes) || Object.keys(shapes).length === 0) {
      throw new ArgumentError('answerShapes must map at least one definition name to the path of a shape file')
    }
    // One flag per definition, in the order the names were given. A name holding `=` would move
    // the split the command line makes, so it is refused rather than passed on.
    for (const [name, path] of Object.entries(shapes as Record<string, unknown>)) {
      const definition = text('a definition name in answerShapes', name)
      if (definition.includes('=')) throw new ArgumentError('a definition name in answerShapes must not hold "="')
      flags.push('--answer-shape', `${definition}=${text(`answerShapes.${definition}`, path)}`)
    }
  }
  if (options.maxRounds !== undefined) flags.push('--max-rounds', count('maxRounds', options.maxRounds))
  if (options.maxTokens !== undefined) flags.push('--max-tokens', count('maxTokens', options.maxTokens))
  if (options.tools !== undefined) {
    if (!Array.isArray(options.tools) || options.tools.length === 0) throw new ArgumentError('tools must list at least one name')
    // `map` skips a hole in a sparse array and `join` writes it as an empty name, so every index is read.
    const names: string[] = []
    for (let at = 0; at < options.tools.length; at += 1) {
      const word = text('a tool name', options.tools[at])
      if (word.includes(',')) throw new ArgumentError('a tool name must not hold a comma')
      names.push(word)
    }
    flags.push('--tools', names.join(','))
  }
  if (options.noShell === true) flags.push('--no-shell')
  if (options.systemPrompt !== undefined) flags.push('--system-prompt', text('systemPrompt', options.systemPrompt))
  if (options.incognito === true) flags.push('--incognito')
  if (options.resume !== undefined) flags.push('--resume', text('resume', options.resume))
  return flags
}

/** The command line of a one-shot run: one `--json-stream` run of one prompt (CLI-24). */
export function runArguments(prompt: string, options: CommonOptions): string[] {
  refuseUnknown(options, RUN_OPTION_NAMES)
  return ['--json-stream', ...flagsOf(options), '-p', text('the prompt', prompt)]
}

/** The command line of a session: one process reading turns from stdin (CLI-36). */
export function sessionArguments(options: SessionOptions): string[] {
  refuseUnknown(options, SESSION_OPTION_NAMES)
  const flags = ['--json-stream', '--input-format', 'lines']
  if (options.trustInputLines === true) flags.push('--trust-input-lines')
  return [...flags, ...flagsOf(options)]
}
