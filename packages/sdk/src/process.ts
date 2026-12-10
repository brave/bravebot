import { spawn } from 'node:child_process'
import { StringDecoder } from 'node:string_decoder'
import { ProcessError } from './errors.js'
import { LineSplitter, parseLine } from './lines.js'
import type { CommonOptions, ExitInfo, Message } from './types.js'

export interface Handlers {
  /**
   * One line of stdout, read. A promise it returns is an observer's outcome: the operation does not
   * end successfully until it has settled, and a rejection fails the operation.
   */
  message(message: Message): void | PromiseLike<unknown>
  /** The process could not be used: it could not be started, or wrote a line that is not the stream. */
  failed(error: Error): void
  /** The process ended and everything it wrote has been given to `message`. */
  ended(info: ExitInfo): void
}

export interface Running {
  /** Writes one line to stdin and says whether it could. A line is one JSON object, so it holds no raw newline. */
  write(line: string): boolean
  endInput(): void
  /** Marks the run as stopped, so the close is reported to `failed` as a `ProcessError`, not to `ended`. */
  kill(): void
  readonly exited: Promise<ExitInfo>
}

/**
 * What a callback threw, as an `Error`. A value that is not an `Error` is kept as the `cause` and
 * is never converted to text, since its conversion methods are the caller's and can throw. Testing
 * the value can throw as well (a proxy's prototype lookup), so that is guarded too.
 */
function failureOf(thrown: unknown): Error {
  try {
    if (thrown instanceof Error) return thrown
  } catch {
    // Handled as a value that is not an Error.
  }
  return new Error('a callback threw a value that is not an Error', { cause: thrown })
}

/**
 * Whether a callback's return value is a promise. A caller's function typed to return nothing can
 * be an async function, and a rejection of its promise reaches no `try` around the call. Reading
 * `then` can throw (a getter), so this is called where a throw is handled.
 */
export function isPromiseLike(value: unknown): value is PromiseLike<unknown> {
  return (typeof value === 'object' || typeof value === 'function') && value !== null && typeof (value as { then?: unknown }).then === 'function'
}

/**
 * Starts `command` with `args`, reads its stdout a line at a time and hands each line on.
 *
 * Stderr is handed to `onStderr` as text or inherited, and never read here. The library reads from
 * stdout only the fixed fields of the envelope (see `parseLine`).
 */
export function start(args: readonly string[], options: CommonOptions, handlers: Handlers): Running {
  const command = options.command ?? 'bravebot'
  const child = spawn(command, args, {
    cwd: options.cwd,
    env: options.env,
    stdio: ['pipe', 'pipe', options.onStderr ? 'pipe' : 'inherit'],
    windowsHide: true,
  })
  const { stdin, stdout } = child
  if (!stdin || !stdout) throw new ProcessError(`${command} was started without its pipes`)
  let spawnError: Error | undefined
  let stopped = false
  let broken = false
  let number = 0

  // Whatever a caller's callback throws or rejects with, and a line that is not the stream, fail the
  // operation that is waiting and stop the process, since a listener's exception would otherwise be
  // thrown where nothing awaits it. A promise a callback returns is awaited before the operation
  // ends successfully, so a rejection that comes after the process ended still fails it.
  const pending = new Set<Promise<void>>()
  const fail = (error: unknown): void => {
    if (broken) return
    broken = true
    child.kill()
    handlers.failed(failureOf(error))
  }
  const guarded = (body: () => unknown): void => {
    if (broken) return
    try {
      const outcome = body()
      if (isPromiseLike(outcome)) {
        const watched: Promise<void> = Promise.resolve(outcome).then(
          () => undefined,
          (error: unknown) => fail(error),
        )
        pending.add(watched)
        void watched.then(() => pending.delete(watched))
      }
    } catch (error) {
      fail(error)
    }
  }

  const splitter = new LineSplitter()
  const deliver = (lines: string[]): void => {
    for (const line of lines) {
      if (broken) return
      number += 1
      guarded(() => handlers.message(parseLine(line, number)))
    }
  }
  stdout.on('data', (chunk: Buffer) => deliver(splitter.push(chunk)))

  if (options.onStderr && child.stderr) {
    const decoder = new StringDecoder('utf8')
    const sink = options.onStderr
    child.stderr.on('data', (chunk: Buffer) =>
      guarded(() => {
        const text = decoder.write(chunk)
        return text === '' ? undefined : sink(text)
      }),
    )
    child.stderr.on('end', () =>
      guarded(() => {
        const text = decoder.end()
        return text === '' ? undefined : sink(text)
      }),
    )
  }

  // A write to a process that has ended is reported by the stream's error event, which would
  // otherwise be thrown. The process ending is what the caller learns of.
  stdin.on('error', () => undefined)

  const exited = new Promise<ExitInfo>((resolve) => {
    child.on('error', (error) => {
      spawnError = error
      handlers.failed(new ProcessError(`${command} could not be started`, { cause: error }))
      resolve({ code: null, signal: null, error })
    })
    child.on('close', (code, signal) => {
      deliver(splitter.end())
      const info: ExitInfo = { code, signal }
      if (spawnError) info.error = spawnError
      const finish = (): void => {
        if (!broken && !spawnError) {
          if (stopped) handlers.failed(new ProcessError(`${command} was stopped`, { code, signal }))
          else handlers.ended(info)
        }
      }
      // The process is over, but a callback's promise may still reject, and that rejection fails the operation.
      if (pending.size > 0) void Promise.all([...pending]).then(finish)
      else finish()
      resolve(info)
    })
  })

  let abort: (() => void) | undefined
  if (options.signal) {
    const signal = options.signal
    abort = () => {
      stopped = true
      child.kill()
    }
    if (signal.aborted) abort()
    else signal.addEventListener('abort', abort, { once: true })
    void exited.then(() => signal.removeEventListener('abort', abort as () => void))
  }

  return {
    write(line) {
      if (!stdin.writable) return false
      stdin.write(`${line}\n`)
      return true
    },
    endInput() {
      if (stdin.writable) stdin.end()
    },
    kill() {
      stopped = true
      child.kill()
    },
    exited,
  }
}
