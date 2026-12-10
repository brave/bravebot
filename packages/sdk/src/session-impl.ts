import { sessionArguments } from './args.js'
import { ArgumentError, InputRefusedError, ProcessError } from './errors.js'
import { isEvent } from './lines.js'
import { Mailbox } from './mailbox.js'
import { isPromiseLike, start } from './process.js'
import type { BravebotEvent, ExitInfo, Positions, QuestionEvent, SessionOptions, Turn } from './types.js'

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
          return undefined
        }
        const event = message.event
        // What routes a question and a refusal is read before any callback receives the event: the
        // callbacks are given the object itself, and one that changes it must not change which
        // question is answered, how many questions the decline holds or which line was refused.
        const question = isEvent(event, 'question') ? { event, id: event.id, count: Array.isArray(event.questions) ? event.questions.length : 0 } : undefined
        const refusal = isEvent(event, 'input_refused') ? { line: event.line, reason: String(event.reason) } : undefined
        // The refusal of a probe line is the library's own and says nothing to the caller.
        if (refusal) {
          const probe = this.#probes.get(refusal.line)
          if (probe) {
            this.#probes.delete(refusal.line)
            probe()
            return undefined
          }
        }
        this.#events.push(event)
        const observed = options.onEvent?.(event)
        if (question) this.#questioned(question)
        else if (refusal) this.#refused(refusal.line, refusal.reason)
        return observed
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

  #refused(line: number, reason: string): void {
    const unresolved = this.#unresolved.indexOf(line)
    if (unresolved >= 0) this.#unresolved.splice(unresolved, 1)
    const reject = this.#refusals.get(line)
    if (!reject) return
    this.#refusals.delete(line)
    reject(new InputRefusedError(line, reason))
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

  /**
   * Answers a `question` event by position: one array for each question, and an empty array declines
   * it. Positions that are not arrays of integers are refused here, and what is sent is a copy of
   * what was checked. Whether they fit the question is for the command line to say.
   */
  answer(id: number, choices: Positions): void {
    const copied = positionsOf(choices)
    if (!copied) throw new ArgumentError('the choices must be an array of arrays of integers')
    this.#send({ type: 'answer', id, choices: copied })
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
      waiting.commit()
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

  /** `question` holds the id and the number of questions as they were when the event arrived. */
  #questioned(question: { event: QuestionEvent; id: number; count: number }): void {
    const { event, id, count } = question
    const handler = this.#options.onQuestion
    if (!handler) return
    // The failure callback is an observer: one that throws leaves the question as it was handled.
    const report = (error: unknown): void => {
      try {
        const observed = this.#options.onError?.(error instanceof Error ? error : new Error(String(error)))
        // An async observer's rejection is consumed here, so it cannot end the host or the decline.
        if (isPromiseLike(observed)) observed.then(undefined, () => undefined)
      } catch {
        // Nothing is left to tell.
      }
    }
    // A handler that fails, or returns something that is not positions, declines each question.
    const decline = (): Positions => Array.from({ length: count }, () => [])
    const answer = async (): Promise<void> => {
      let choices: Positions
      try {
        const given = await handler(event)
        const copied = positionsOf(given)
        if (copied) {
          choices = copied
        } else {
          choices = decline()
          report(new ArgumentError('onQuestion must return an array of arrays of integers'))
        }
      } catch (error) {
        choices = decline()
        report(error)
      }
      try {
        if (!this.#inputClosed) this.answer(id, choices)
      } catch (error) {
        report(error)
      }
    }
    void answer().catch(report)
  }
}

/**
 * A fresh copy of `value` when every slot of both arrays holds an integer, and `undefined` when it
 * does not. A hole is no slot and is not positions. Each entry is read once and only the copy is
 * sent, so what is written is what was checked, whatever serialization or accessors `value` has.
 */
function positionsOf(value: unknown): number[][] | undefined {
  if (!Array.isArray(value)) return undefined
  const copy: number[][] = []
  const outer = value.length
  for (let at = 0; at < outer; at += 1) {
    const one: unknown = value[at]
    if (!Array.isArray(one)) return undefined
    const positions: number[] = []
    const inner = one.length
    for (let slot = 0; slot < inner; slot += 1) {
      const position: unknown = one[slot]
      if (typeof position !== 'number' || !Number.isInteger(position)) return undefined
      positions.push(position)
    }
    copy.push(positions)
  }
  return copy
}
