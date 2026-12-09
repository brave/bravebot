import { sessionArguments } from './args.js'
import { ArgumentError, InputRefusedError, ProcessError } from './errors.js'
import { isEvent } from './lines.js'
import { Mailbox } from './mailbox.js'
import { start } from './process.js'
import type { BravebotEvent, ExitInfo, InputRefusedEvent, Positions, QuestionEvent, SessionOptions, Turn } from './types.js'

/**
 * One `bravebot --json-stream --input-format lines` process and the conversation it carries
 * (CLI-36). Turns run one after another over one session record.
 *
 * The session sends lines and reads lines. It decides nothing from what the process writes except
 * the envelope: whether a line is an event or a result, for an event named `question` its `id`,
 * which an answer must name and the number of its questions, which fixes how many empty arrays a
 * decline carries, and for an event named `input_refused` its line number, which says which line it
 * sent was not taken.
 */
export class SessionCore {
  readonly #running: ReturnType<typeof start>
  /** Each turn that ended, with the line the library took it to be the turn of (see `#unresolved`). */
  readonly #turns = new Mailbox<{ turn: Turn; line: number | undefined }>()
  readonly #options: SessionOptions
  /** For each line sent that a `prompt` call is waiting on, how that call is told the line was refused. */
  readonly #refusals = new Map<number, (error: InputRefusedError) => void>()
  /**
   * The numbers of the prompt and steer lines sent that neither ended in a result nor were refused,
   * oldest first. Turns end in the order their lines were sent, and the command line writes the
   * refusal of a line before anything that a later line causes, so a result belongs to the first
   * entry unless that line is refused later and the result belongs to an entry before it.
   */
  readonly #unresolved: number[] = []
  /** For each probe line sent, how the wait for its refusal ends. */
  readonly #probes = new Map<number, () => void>()
  #events: BravebotEvent[] = []
  #inputClosed = false
  #lines = 0

  /**
   * `begin` starts the process. The public `Session` passes `start`, and a test passes a function
   * that delivers the process's output itself. This class is not exported from the package entry point.
   */
  constructor(options: SessionOptions, begin: typeof start) {
    this.#options = options
    this.#running = begin(sessionArguments(options), options, {
      message: (message) => {
        if (message.type === 'result') {
          this.#turns.push({ turn: { events: this.#events, result: message.result }, line: this.#unresolved.shift() })
          this.#events = []
          return
        }
        // The refusal of a probe line is the library's own and says nothing to the caller.
        if (isEvent(message.event, 'input_refused')) {
          const probe = this.#probes.get(message.event.line)
          if (probe) {
            this.#probes.delete(message.event.line)
            probe()
            return
          }
        }
        this.#events.push(message.event)
        options.onEvent?.(message.event)
        if (isEvent(message.event, 'question')) this.#questioned(message.event)
        else if (isEvent(message.event, 'input_refused')) this.#refused(message.event)
      },
      failed: (error) => {
        this.#turns.fail(error)
        this.#settleProbes()
      },
      ended: (info) => {
        this.#settleProbes()
        if (!this.#inputClosed) this.#turns.fail(new ProcessError('bravebot ended while the session was open', info))
        // A signal is not the process's own status: the turns that were still to end did not.
        else if (info.signal !== null) this.#turns.fail(new ProcessError('bravebot was ended by a signal while the session closed', info))
        else this.#turns.end()
      },
    })
  }

  /**
   * Writes one line and gives its number among the lines sent, which is the `line` of the
   * `input_refused` event the command line writes if it does not take it. `undefined` when the
   * process could no longer be written to.
   */
  #send(line: Record<string, unknown>): number | undefined {
    if (this.#inputClosed) throw new ProcessError('the session is closed')
    if (!this.#running.write(JSON.stringify(line))) return undefined
    this.#lines += 1
    return this.#lines
  }

  /** Ends every wait for a probe's refusal: once the process is over no further refusal can come. */
  #settleProbes(): void {
    const waiting = [...this.#probes.values()]
    this.#probes.clear()
    for (const settle of waiting) settle()
  }

  /**
   * Resolves once the command line has read the line sent just before the probe, which it does when
   * it refuses the probe: it refuses lines in the order it reads them, and a line that was refused
   * was refused before. The probe is an answer to question 0, which is never asked, so it is always
   * refused and never changes the conversation. It resolves at once when nothing can be sent.
   */
  #read(): Promise<void> {
    if (this.#inputClosed) return Promise.resolve()
    return new Promise<void>((resolve) => {
      const line = this.#send({ type: 'answer', id: 0, choices: [] })
      if (line === undefined) resolve()
      else this.#probes.set(line, resolve)
    })
  }

  #refused(event: InputRefusedEvent): void {
    const unresolved = this.#unresolved.indexOf(event.line)
    if (unresolved >= 0) this.#unresolved.splice(unresolved, 1)
    const reject = this.#refusals.get(event.line)
    if (!reject) return
    this.#refusals.delete(event.line)
    reject(new InputRefusedError(event.line, String(event.reason)))
  }

  /**
   * Starts a turn with `text`. A prompt sent while a turn runs waits and runs after it. Unless the
   * session was started with `trustInputLines`, the planner is given a reference to `text` and
   * never the words. Text that is not a string is refused here; whether a string is acceptable, an
   * empty one for example, is for the command line to say, and it says so with an `input_refused`
   * event.
   */
  send(text: string): void {
    this.#submit('prompt', text)
  }

  /**
   * Delivers `text` to the turn that is running at its next round boundary, when the session was
   * started with `trustInputLines`. Without it the command line does not take a steer into the
   * running turn: `text` waits and runs as a turn of its own, as a prompt does. With no turn running it
   * also starts a turn of its own.
   */
  steer(text: string): void {
    this.#submit('steer', text)
  }

  #submit(type: 'prompt' | 'steer', text: string): number | undefined {
    if (typeof text !== 'string') throw new ArgumentError(`the ${type} must be a string`)
    const number = this.#send({ type, text })
    if (number !== undefined) this.#unresolved.push(number)
    return number
  }

  /** Ends the turn that is running. Prompts waiting behind it still run. */
  stop(): void {
    this.#send({ type: 'stop' })
  }

  /** Answers a `question` event by position: one array for each question, and an empty array declines it. */
  answer(id: number, choices: Positions): void {
    this.#send({ type: 'answer', id, choices })
  }

  /**
   * Resolves with the next turn to end, in the order the turns end, and with `undefined` once the
   * session is closed and every turn has ended. Rejects if the process failed.
   */
  nextTurn(): Promise<Turn | undefined> {
    return this.#turns.next().then((step) => (step.done ? undefined : step.value.turn))
  }

  /**
   * Sends `text` and resolves with the next turn to end after the line was sent. This is the turn of
   * `text` only while no other turn is running or waiting, since turns end in order and a `steer` may
   * start a turn of its own. A turn that had ended and was not read before the call is not taken: it
   * stays for `nextTurn`. Rejects with an `InputRefusedError`, and leaves the session usable, when the
   * command line does not take the line.
   *
   * A turn sent before this line can end before the command line has read it. That result is this
   * prompt's only if the line was taken, so the call waits until the command line has read the line,
   * and a refusal in that time gives the result back to `nextTurn`.
   */
  async prompt(text: string): Promise<Turn> {
    const number = this.#submit('prompt', text)
    // Only a result that ends after the line was sent can be this prompt's: one already waiting to be
    // read belongs to an earlier turn and stays for `nextTurn`.
    const waiting = this.#turns.takeNext()
    let refused: Promise<never> | undefined
    if (number !== undefined) {
      // The wait is withdrawn when the refusal is dispatched, before any line read after it: a result
      // written in the same chunk goes to the next reader and not to this refused prompt.
      refused = new Promise<never>((_, reject) =>
        this.#refusals.set(number, (error) => {
          waiting.cancel()
          reject(error)
        }),
      )
    }
    try {
      const step = await (refused ? Promise.race([waiting.result, refused]) : waiting.result)
      if (step.done) throw new ProcessError('the session ended before the turn did')
      const { turn, line } = step.value
      // A result taken for an earlier line may be that turn's and not this one's, and it is this
      // prompt's only if the line is taken, which the command line has not said yet.
      if (refused && number !== undefined && line !== undefined && line < number) await Promise.race([this.#read(), refused])
      return turn
    } catch (error) {
      // A refused line makes no turn, so the wait is withdrawn: a later turn is not this one's.
      waiting.cancel()
      throw error
    } finally {
      if (number !== undefined) this.#refusals.delete(number)
    }
  }

  /** Closes stdin, which ends the process once every turn has ended. Resolves with how it ended. */
  close(): Promise<ExitInfo> {
    if (!this.#inputClosed) {
      this.#inputClosed = true
      this.#running.endInput()
    }
    return this.#running.exited
  }

  /** Stops the process without waiting for its turns. */
  kill(): Promise<ExitInfo> {
    this.#inputClosed = true
    this.#running.kill()
    return this.#running.exited
  }

  #questioned(event: QuestionEvent): void {
    const handler = this.#options.onQuestion
    if (!handler) return
    // The failure callback is an observer: one that throws leaves the question as it was handled.
    const report = (error: unknown): void => {
      try {
        this.#options.onError?.(error instanceof Error ? error : new Error(String(error)))
      } catch {
        // Nothing is left to tell.
      }
    }
    // A handler that fails, or returns something that is not positions, declines each question.
    const decline = (): Positions => event.questions.map(() => [])
    const answer = async (): Promise<void> => {
      let choices: Positions
      try {
        const given = await handler(event)
        if (isPositions(given)) {
          choices = given
        } else {
          choices = decline()
          report(new ArgumentError('onQuestion must return an array of arrays of integers'))
        }
      } catch (error) {
        choices = decline()
        report(error)
      }
      try {
        if (!this.#inputClosed) this.answer(event.id, choices)
      } catch (error) {
        report(error)
      }
    }
    void answer().catch(report)
  }
}

/** Every slot of both arrays holds what a position needs. A hole is no slot, and is not positions. */
function isPositions(value: unknown): value is Positions {
  if (!Array.isArray(value)) return false
  for (let at = 0; at < value.length; at += 1) {
    const one: unknown = value[at]
    if (!Array.isArray(one)) return false
    for (let slot = 0; slot < one.length; slot += 1) {
      if (!Number.isInteger(one[slot])) return false
    }
  }
  return true
}
