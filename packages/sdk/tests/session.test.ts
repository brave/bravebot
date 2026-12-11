import assert from 'node:assert/strict'
import { test } from 'node:test'
import { ArgumentError, InputRefusedError, ProcessError, startSession, type QuestionEvent, type RunResult, type SessionOptions, type Turn } from '../src/index.js'
import type { Handlers, Running } from '../src/process.js'
import { SessionCore as Session } from '../src/session-impl.js'
import { fake } from './support/fake.js'
import { cleanUp, processGone, within } from './support/wait.js'

const opened: Session[] = []

/** Starts a session that the test ends even when it fails before it closes the session. */
function open(options: SessionOptions): Session {
  const session = startSession(options)
  opened.push(session)
  return session
}

async function withFake<T>(scenario: string, body: (stand: ReturnType<typeof fake>) => Promise<T>): Promise<T> {
  const stand = fake(scenario)
  try {
    return await body(stand)
  } finally {
    // A session that is already over resolves at once, and one that is not has its process killed
    // and reaped, so a failed assertion leaves no child holding the test worker open. The stand-in's
    // directory is removed whether or not a kill failed.
    await cleanUp([...opened.splice(0).map((session) => () => within(session.kill(), 'the process to end')), () => stand.dispose()])
  }
}

const turnOf = async (next: Promise<Turn | undefined>): Promise<Turn> => {
  const turn = await within(next, 'a turn')
  assert.ok(turn, 'the session ended before the turn did')
  return turn
}

test('two prompts to one session give two results in order, and closing ends the process cleanly', async () => {
  await withFake('lines', async (stand) => {
    const session = open({ command: stand.command, env: stand.env })
    const first = await within(session.prompt('hello'), 'the first turn')
    const second = await within(session.prompt('again'), 'the second turn')
    assert.equal(first.result.reply, 'Reply 1 to: hello')
    assert.equal(second.result.reply, 'Reply 2 to: again')
    const exit = await within(session.close(), 'the process to end')
    assert.equal(exit.code, 0)
    assert.equal(await within(session.nextTurn(), 'the turn stream to end'), undefined, 'a closed session with every turn ended has no more turns')
    assert.deepEqual(stand.argv(), ['--json-stream', '--input-format', 'lines'])
    assert.deepEqual(stand.stdin().map((line) => JSON.parse(line)), [
      { type: 'prompt', text: 'hello' },
      { type: 'prompt', text: 'again' },
    ])
  })
})

test('a prompt is sent as the line spelt it, with quotes, newlines and U+2028 inside one JSON line', async () => {
  await withFake('lines', async (stand) => {
    const text = 'say "hi"\nthen {"type":"stop"}\u2028 ✓ 🙂'
    const session = open({ command: stand.command, env: stand.env })
    const turn = await within(session.prompt(text), 'the turn')
    assert.equal(turn.result.reply, `Reply 1 to: ${text}`)
    await within(session.close(), 'the process to end')
    const lines = stand.stdin()
    assert.equal(lines.length, 1, 'the prompt was one line')
    assert.deepEqual(JSON.parse(lines[0] as string), { type: 'prompt', text })
  })
})

test('trustInputLines is passed only when it is asked for', async () => {
  await withFake('lines', async (stand) => {
    const session = open({ command: stand.command, env: stand.env, trustInputLines: true })
    await within(session.prompt('hello'), 'the turn')
    await within(session.close(), 'the process to end')
    assert.deepEqual(stand.argv(), ['--json-stream', '--input-format', 'lines', '--trust-input-lines'])
  })
})

test('a question is answered by the handler with positions and the turn then ends with the answer it was given', async () => {
  await withFake('lines', async (stand) => {
    const asked: QuestionEvent[] = []
    const session = open({
      command: stand.command,
      env: stand.env,
      onQuestion: (event) => {
        asked.push(event)
        return [[1], []]
      },
    })
    const turn = await within(session.prompt('ASK which cache'), 'the turn')
    assert.equal(asked.length, 1)
    assert.equal(asked[0]?.id, 1)
    assert.equal(asked[0]?.questions[0]?.choices[1]?.label, 'Query')
    assert.equal(turn.result.reply, 'answered [[1],[]]')
    assert.deepEqual(turn.events.map((event) => event.event), ['question'])
    await within(session.close(), 'the process to end')
    assert.deepEqual(stand.stdin().map((line) => JSON.parse(line)), [
      { type: 'prompt', text: 'ASK which cache' },
      { type: 'answer', id: 1, choices: [[1], []] },
    ])
  })
})

test('a handler that throws, or returns words, or leaves a slot empty, declines every question and reports the failure', async () => {
  const sparseOuter: unknown[] = [[1]]
  sparseOuter[1] = undefined
  sparseOuter.length = 2
  delete sparseOuter[1]
  const sparseInner: unknown[] = []
  sparseInner.length = 1
  for (const handler of [
    () => {
      throw new Error('handler failed')
    },
    () => ['HTTP'] as never,
    () => [['1']] as never,
    () => [[1.5]] as never,
    () => sparseOuter as never,
    () => [sparseInner, []] as never,
  ]) {
    await withFake('lines', async (stand) => {
      const failures: Error[] = []
      const session = open({ command: stand.command, env: stand.env, onQuestion: handler, onError: (error) => failures.push(error) })
      const turn = await within(session.prompt('ASK which cache'), 'the turn')
      assert.equal(turn.result.reply, 'answered [[],[]]')
      assert.equal(failures.length, 1)
      await within(session.close(), 'the process to end')
    })
  }
})

test('a failure callback that throws does not stop the decline from reaching the turn that waits for it', async () => {
  await withFake('lines', async (stand) => {
    const session = open({
      command: stand.command,
      env: stand.env,
      onQuestion: () => {
        throw new Error('handler failed')
      },
      onError: () => {
        throw new Error('the observer failed too')
      },
    })
    const turn = await within(session.prompt('ASK which cache'), 'the turn')
    assert.equal(turn.result.reply, 'answered [[],[]]')
    await within(session.close(), 'the process to end')
  })
})

test('without a handler a question is not answered by the library', async () => {
  await withFake('lines', async (stand) => {
    const events: string[] = []
    let refused = 0
    let onRefused: () => void = () => undefined
    const session = open({
      command: stand.command,
      env: stand.env,
      onEvent: (event) => {
        events.push(event.event)
        if (event.event === 'input_refused') {
          refused += 1
          onRefused()
        }
      },
    })
    const refusals = (count: number): Promise<void> =>
      within(
        new Promise<void>((resolve) => {
          onRefused = () => refused >= count && resolve()
          onRefused()
        }),
        `${count} input_refused events`,
      )
    session.send('ASK which cache')
    // The stand-in writes the question before it reads the next line. Each probe is refused only
    // after every line sent before it was read, so once the second is refused the stand-in has read
    // anything the library would have sent in answer to the question.
    session.answer(98, [[0]])
    await refusals(1)
    session.answer(97, [[0]])
    await refusals(2)
    assert.ok(events.includes('question'), events.join(','))
    assert.deepEqual(stand.stdin().map((line) => JSON.parse(line)), [
      { type: 'prompt', text: 'ASK which cache' },
      { type: 'answer', id: 98, choices: [[0]] },
      { type: 'answer', id: 97, choices: [[0]] },
    ])
    await within(session.kill(), 'the process to end')
  })
})

test('an answer, a stop and a steer are sent as the lines CLI-36 names, and an input_refused event is surfaced as an event', async () => {
  await withFake('lines', async (stand) => {
    const session = open({ command: stand.command, env: stand.env })
    session.send('ASK first')
    session.answer(1, [[0], [0, 1]])
    const turn = await turnOf(session.nextTurn())
    assert.equal(turn.result.reply, 'answered [[0],[0,1]]')
    // The stand-in refuses an answer to a question that is not waiting, as the command line does.
    session.answer(99, [[0]])
    session.steer('think harder')
    session.stop()
    const stopped = await turnOf(session.nextTurn())
    assert.equal(stopped.result.reason, 'stopped')
    const kinds = stopped.events.map((event) => event.event)
    assert.ok(kinds.includes('input_refused'), kinds.join(','))
    const refusal = stopped.events.find((event) => event.event === 'input_refused') as { reason: string }
    assert.equal(refusal.reason, 'no_such_question')
    await within(session.close(), 'the process to end')
    assert.deepEqual(stand.stdin().map((line) => JSON.parse(line)), [
      { type: 'prompt', text: 'ASK first' },
      { type: 'answer', id: 1, choices: [[0], [0, 1]] },
      { type: 'answer', id: 99, choices: [[0]] },
      { type: 'steer', text: 'think harder' },
      { type: 'stop' },
    ])
  })
})

test('a prompt the command line refuses rejects with its reason, and a later prompt gets its own turn', async () => {
  await withFake('lines', async (stand) => {
    const session = open({ command: stand.command, env: stand.env })
    // The command line, and not the library, decides that an empty prompt is no turn.
    await assert.rejects(within(session.prompt(''), 'the refusal'), (error: unknown) => {
      assert.ok(error instanceof InputRefusedError)
      assert.equal(error.reason, 'bad_field')
      assert.equal(error.line, 1)
      return true
    })
    await assert.rejects(within(session.prompt('REFUSE-QUEUE'), 'the refusal'), (error: unknown) => error instanceof InputRefusedError && error.reason === 'too_much_waiting' && error.line === 2)
    const turn = await within(session.prompt('hello'), 'the turn')
    assert.equal(turn.result.reply, 'Reply 1 to: hello', 'the turn is the one that was asked for, not one a refused prompt was waiting on')
    await within(session.close(), 'the process to end')
    assert.equal(await within(session.nextTurn(), 'the turn stream to end'), undefined)
  })
})

test('a refusal and the result of the next turn dispatched in one callback go to the right prompts', async () => {
  // The session is given a process whose messages the test delivers itself, one after the other with
  // no turn of the event loop between them, as one chunk of output is delivered, so the order does
  // not depend on how a pipe splits what a process writes.
  const started: { handlers?: Handlers } = {}
  const running: Running = { write: () => true, endInput: () => undefined, kill: () => undefined, exited: new Promise(() => undefined) }
  const session = new Session({}, (_args, _options, given) => {
    started.handlers = given
    return running
  })
  const first = session.prompt('first')
  const second = session.prompt('second')
  const handlers = started.handlers
  assert.ok(handlers, 'the session started its process')
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: 1, reason: 'bad_field' } })
  handlers.message({ type: 'result', result: { ok: true, status: 0, reply: 'second' } as unknown as RunResult })
  await assert.rejects(within(first, 'the refusal'), (error: unknown) => error instanceof InputRefusedError && error.line === 1)
  const turn = await within(second, 'the second turn')
  assert.equal(turn.result.reply, 'second', 'the result went to the prompt that was not refused')
})

test('a result already waiting to be read is not taken by a later prompt, which waits for a turn that ends after its line was sent', async () => {
  const started: { handlers?: Handlers } = {}
  const running: Running = { write: () => true, endInput: () => undefined, kill: () => undefined, exited: new Promise(() => undefined) }
  const session = new Session({}, (_args, _options, given) => {
    started.handlers = given
    return running
  })
  const handlers = started.handlers
  assert.ok(handlers, 'the session started its process')
  const result = (reply: string): RunResult => ({ ok: true, status: 0, reply }) as unknown as RunResult
  session.send('earlier')
  handlers.message({ type: 'result', result: result('earlier') })
  const later = session.prompt('later')
  handlers.message({ type: 'result', result: result('later') })
  const turn = await within(later, 'the later turn')
  assert.equal(turn.result.reply, 'later', 'the prompt took the turn that ended after its line was sent')
  const earlier = await turnOf(session.nextTurn())
  assert.equal(earlier.result.reply, 'earlier', 'the earlier result stayed for nextTurn')
})

test('a prompt the command line refuses leaves a result that was already waiting to be read for nextTurn', async () => {
  const started: { handlers?: Handlers } = {}
  const running: Running = { write: () => true, endInput: () => undefined, kill: () => undefined, exited: new Promise(() => undefined) }
  const session = new Session({}, (_args, _options, given) => {
    started.handlers = given
    return running
  })
  const handlers = started.handlers
  assert.ok(handlers, 'the session started its process')
  session.send('earlier')
  handlers.message({ type: 'result', result: { ok: true, status: 0, reply: 'earlier' } as unknown as RunResult })
  const refused = session.prompt('')
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: 2, reason: 'bad_field' } })
  await assert.rejects(within(refused, 'the refusal'), (error: unknown) => error instanceof InputRefusedError && error.line === 2)
  const earlier = await turnOf(session.nextTurn())
  assert.equal(earlier.result.reply, 'earlier', 'the earlier turn was not consumed by the refused prompt')
})

/** A session whose process the test writes for: `handlers` is what the process would write, and `sent` the lines the session wrote. */
function driven(options: SessionOptions = {}): { session: Session; handlers: Handlers; sent: string[] } {
  const started: { handlers?: Handlers } = {}
  const sent: string[] = []
  const running: Running = { write: (line) => (sent.push(line), true), endInput: () => undefined, kill: () => undefined, exited: new Promise(() => undefined) }
  const session = new Session(options, (_args, _options, given) => {
    started.handlers = given
    return running
  })
  assert.ok(started.handlers, 'the session started its process')
  return { session, handlers: started.handlers, sent }
}

const finished = (reply: string): RunResult => ({ ok: true, status: 0, reply }) as unknown as RunResult
const nextMacrotask = (): Promise<void> => new Promise((resolve) => setImmediate(resolve))

/** Resolves once `condition` holds, checking after each turn of the event loop, and rejects at the deadline. */
async function until(condition: () => boolean, what: string): Promise<void> {
  // The deadline is checked inside the loop, so a condition that never holds leaves no work behind
  // once the wait has rejected.
  const deadline = Date.now() + 10_000
  while (!condition()) {
    if (Date.now() >= deadline) throw new Error(`timed out waiting for ${what}`)
    await nextMacrotask()
  }
}

const asked = (id: number, questions: number): unknown => ({
  schema: 1,
  event: 'question',
  id,
  questions: Array.from({ length: questions }, () => ({ header: 'H', question: 'Q?', choices: [{ label: 'A', detail: null }], multiple: false })),
})

test('a question is answered under the id it had and with the question count it had, whatever an observer did to the event', async () => {
  for (const mutate of [
    (event: QuestionEvent) => {
      event.questions.length = 0
    },
    (event: QuestionEvent) => {
      event.id = 99
    },
    (event: QuestionEvent) => {
      event.questions = [] as never
    },
  ]) {
    const { session, handlers, sent } = driven({
      onEvent: (event) => mutate(event as QuestionEvent),
      onQuestion: () => {
        throw new Error('handler failed')
      },
    })
    void session
    handlers.message({ type: 'event', event: asked(7, 3) as never })
    await until(() => sent.length === 1, 'the decline')
    assert.deepEqual(JSON.parse(sent[0] as string), { type: 'answer', id: 7, choices: [[], [], []] })
  }
})

test('a handler that changes the question and then fails still declines the question it was asked', async () => {
  const { handlers, sent } = driven({
    onQuestion: (event) => {
      event.questions.splice(0, 2)
      event.id = 5
      throw new Error('handler failed')
    },
  })
  handlers.message({ type: 'event', event: asked(2, 3) as never })
  await until(() => sent.length === 1, 'the decline')
  assert.deepEqual(JSON.parse(sent[0] as string), { type: 'answer', id: 2, choices: [[], [], []] })
})

test('positions are sent as the plain arrays of integers that were checked, whatever the arrays do when they are serialized or read again', async () => {
  const withToJson = [[1]]
  Object.defineProperty(withToJson, 'toJSON', { value: () => 'hostile' })
  Object.defineProperty(withToJson[0], 'toJSON', { value: () => 'hostile' })
  let reads = 0
  const flipping: unknown[] = [[0]]
  Object.defineProperty(flipping[0], 0, { get: () => (reads++ === 0 ? 4 : 'hostile'), enumerable: true })
  for (const [given, wire] of [
    [withToJson, [[1]]],
    [flipping, [[4]]],
  ] as const) {
    const { handlers, sent } = driven({ onQuestion: () => given as never })
    handlers.message({ type: 'event', event: asked(1, 1) as never })
    await until(() => sent.length === 1, 'the answer')
    assert.deepEqual(JSON.parse(sent[0] as string), { type: 'answer', id: 1, choices: wire })
  }
})

test('a direct answer is sent as a copy of the positions that were checked, and positions that are not integers are refused before anything is written', () => {
  const { session, sent } = driven()
  const hostile = [[2]]
  Object.defineProperty(hostile[0], 'toJSON', { value: () => 'hostile' })
  session.answer(3, hostile)
  assert.deepEqual(JSON.parse(sent[0] as string), { type: 'answer', id: 3, choices: [[2]] })
  const sparse: unknown[] = []
  sparse.length = 1
  for (const bad of [['x'], [['1']], [[1.5]], [sparse], sparse, 'words', undefined]) {
    assert.throws(() => session.answer(3, bad as never), ArgumentError)
  }
  assert.equal(sent.length, 1, 'nothing was written for the refused positions')
})

test('a later turn does not reach a waiting nextTurn before an earlier turn that a refused prompt gives back', async () => {
  const { session, handlers } = driven()
  session.send('a')
  session.send('b')
  const refused = session.prompt('')
  const reader = session.nextTurn()
  // Both earlier turns end before the command line has read the third line.
  handlers.message({ type: 'result', result: finished('a') })
  handlers.message({ type: 'result', result: finished('b') })
  await nextMacrotask()
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: 3, reason: 'bad_field' } })
  await assert.rejects(within(refused, 'the refusal'), (error: unknown) => error instanceof InputRefusedError && error.line === 3)
  assert.equal((await turnOf(reader)).result.reply, 'a', 'the reader got the earlier turn first')
  assert.equal((await turnOf(session.nextTurn())).result.reply, 'b')
})

test('a turn a prompt keeps is not given again, and a later turn goes to the waiting nextTurn', async () => {
  const { session, handlers, sent } = driven()
  session.send('a')
  session.send('b')
  const later = session.prompt('later')
  const reader = session.nextTurn()
  handlers.message({ type: 'result', result: finished('a') })
  handlers.message({ type: 'result', result: finished('b') })
  await nextMacrotask()
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: sent.length, reason: 'no_such_question' } })
  assert.equal((await within(later, 'the later turn')).result.reply, 'a')
  assert.equal((await turnOf(reader)).result.reply, 'b')
})

test('two prompts that are both refused after earlier turns ended give those turns back to nextTurn in the order they ended', async () => {
  const { session, handlers } = driven()
  session.send('a')
  session.send('b')
  const first = session.prompt('')
  const second = session.prompt('')
  // Both earlier turns end before the command line has read the third and fourth lines.
  handlers.message({ type: 'result', result: finished('a') })
  handlers.message({ type: 'result', result: finished('b') })
  await nextMacrotask()
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: 3, reason: 'bad_field' } })
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: 4, reason: 'bad_field' } })
  await assert.rejects(within(first, 'the first refusal'), (error: unknown) => error instanceof InputRefusedError && error.line === 3)
  await assert.rejects(within(second, 'the second refusal'), (error: unknown) => error instanceof InputRefusedError && error.line === 4)
  assert.equal((await turnOf(session.nextTurn())).result.reply, 'a')
  assert.equal((await turnOf(session.nextTurn())).result.reply, 'b')
})

test('a prompt sent after a turn ended does not take that turn when another prompt releases it, and waits for a turn that ends after its line', async () => {
  const { session, handlers, sent } = driven()
  session.send('a')
  session.send('b')
  const first = session.prompt('p1')
  handlers.message({ type: 'result', result: finished('a') })
  await until(() => sent.length === 4, 'the probe of the first prompt')
  // The turn of b ends while the first prompt still holds the turn of a for its probe, and before the second prompt is sent.
  handlers.message({ type: 'result', result: finished('b') })
  let settled = false
  const second = session.prompt('p2').then((turn) => {
    settled = true
    return turn
  })
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: 4, reason: 'no_such_question' } })
  assert.equal((await within(first, 'the first prompt')).result.reply, 'a')
  // Nothing can be waited for, since the check is that the second prompt did not settle: a macrotask
  // runs after every promise reaction that the release of the first prompt queued.
  await nextMacrotask()
  assert.equal(settled, false, 'the turn that ended before the second prompt was sent stays for nextTurn')
  assert.equal((await turnOf(session.nextTurn())).result.reply, 'b')
  handlers.message({ type: 'result', result: finished('c') })
  await until(() => sent.length === 6, 'the probe of the second prompt')
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: 6, reason: 'no_such_question' } })
  assert.equal((await within(second, 'the second prompt')).result.reply, 'c', 'the turn that ended after the line was sent')
})

test('a prompt the command line refuses after an earlier turn ended rejects, and leaves that turn for nextTurn', async () => {
  const { session, handlers } = driven()
  session.send('earlier')
  const refused = session.prompt('')
  // The earlier turn ends before the command line has read the second line.
  handlers.message({ type: 'result', result: finished('earlier') })
  await nextMacrotask()
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: 2, reason: 'bad_field' } })
  await assert.rejects(within(refused, 'the refusal'), (error: unknown) => error instanceof InputRefusedError && error.line === 2)
  const earlier = await turnOf(session.nextTurn())
  assert.equal(earlier.result.reply, 'earlier', 'the earlier turn was not consumed by the refused prompt')
})

test('a prompt is settled by an earlier turn that ended before its line was read only once the line was taken', async () => {
  const seen: string[] = []
  const { session, handlers, sent } = driven({ onEvent: (event) => seen.push(event.event) })
  session.send('earlier')
  let settled = false
  const later = session.prompt('later').then((turn) => {
    settled = true
    return turn
  })
  handlers.message({ type: 'result', result: finished('earlier') })
  // Nothing can be waited for here, since the check is that the prompt has not settled: a macrotask
  // runs after every promise reaction the delivered result queued, including the prompt taking it, so
  // a prompt that settled on the result alone would already have set `settled`.
  await nextMacrotask()
  assert.equal(settled, false, 'the result alone does not settle a line that may still be refused')
  // The command line reads lines in order and refuses the probe the library sent after the prompt, which says the prompt was read.
  // The probe is an answer to question 0, which the command line never asks.
  assert.deepEqual(JSON.parse(sent[sent.length - 1] as string), { type: 'answer', id: 0, choices: [] })
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: sent.length, reason: 'no_such_question' } })
  const turn = await within(later, 'the later turn')
  assert.equal(turn.result.reply, 'earlier', 'the first turn that ended after the line was sent')
  // The refusal of the probe is the library's own: it is in no observer and in no later turn's events.
  handlers.message({ type: 'result', result: finished('next') })
  const next = await turnOf(session.nextTurn())
  assert.deepEqual(next.events, [], 'the probe refusal is not an event of the next turn')
  assert.deepEqual(turn.events, [])
  assert.deepEqual(seen, [], 'the probe refusal did not reach onEvent')
})

/** A prompt whose earlier turn ended before its line was read, so it waits on its probe. */
async function waitingOnProbe(): Promise<{ session: Session; handlers: Handlers; later: Promise<Turn> }> {
  const made = driven()
  made.session.send('earlier')
  const later = made.session.prompt('later')
  made.handlers.message({ type: 'result', result: finished('earlier') })
  await nextMacrotask()
  return { ...made, later }
}

test('a prompt that waits on its probe settles with the turn it took when the process fails', async () => {
  const { handlers, later } = await waitingOnProbe()
  handlers.failed(new ProcessError('the process failed'))
  assert.equal((await within(later, 'the prompt')).result.reply, 'earlier')
})

test('a prompt that waits on its probe settles with the turn it took when the process ends', async () => {
  const { handlers, later } = await waitingOnProbe()
  handlers.ended({ code: 0, signal: null })
  assert.equal((await within(later, 'the prompt')).result.reply, 'earlier')
})

test('a prompt whose session was closed before the result arrived settles with the turn it took and sends no probe', async () => {
  const { session, handlers, sent } = driven()
  session.send('earlier')
  const later = session.prompt('later')
  const written = sent.length
  void session.close()
  handlers.message({ type: 'result', result: finished('earlier') })
  assert.equal((await within(later, 'the prompt')).result.reply, 'earlier')
  assert.equal(sent.length, written, 'nothing was written after the session closed')
})

test('a session with no question handler learns that a prompt was read with an answer to question 0, whose refusal the caller never sees', async () => {
  const started: { handlers?: Handlers } = {}
  const sent: string[] = []
  const seen: string[] = []
  const running: Running = { write: (line) => (sent.push(line), true), endInput: () => undefined, kill: () => undefined, exited: new Promise(() => undefined) }
  const session = new Session({ onEvent: (event) => seen.push(event.event) }, (_args, _options, given) => {
    started.handlers = given
    return running
  })
  const handlers = started.handlers
  assert.ok(handlers, 'the session started its process')
  session.send('earlier')
  const later = session.prompt('later')
  handlers.message({ type: 'result', result: finished('earlier') })
  await nextMacrotask()
  assert.equal(sent.length, 3, 'the two prompts and one probe')
  // The command line numbers its questions from 1, so an id of 0 is never waiting and never answers a real question.
  assert.deepEqual(JSON.parse(sent[2] as string), { type: 'answer', id: 0, choices: [] })
  handlers.message({ type: 'event', event: { schema: 1, event: 'input_refused', line: 3, reason: 'no_such_question' } })
  await within(later, 'the later turn')
  assert.deepEqual(seen, [], 'the refusal of the probe did not reach onEvent')
})

test('a throw from onEvent rejects the next turn of a session and stops the process, and the failure is the one thrown', async () => {
  await withFake('hang', async (stand) => {
    const failure = new Error('the observer failed')
    const session = open({
      command: stand.command,
      env: stand.env,
      onEvent: () => {
        throw failure
      },
    })
    await assert.rejects(within(session.nextTurn(), 'the rejection'), (error: unknown) => error === failure)
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('an async onEvent that rejects rejects the next turn of a session and stops the process', async () => {
  await withFake('hang', async (stand) => {
    const failure = new Error('the async observer failed')
    const session = open({
      command: stand.command,
      env: stand.env,
      onEvent: async () => {
        throw failure
      },
    })
    await assert.rejects(within(session.nextTurn(), 'the rejection'), (error: unknown) => error === failure)
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('an async onError that rejects does not prevent the decline, and its rejection is consumed', async () => {
  const unhandled: unknown[] = []
  const record = (reason: unknown): void => {
    unhandled.push(reason)
  }
  process.on('unhandledRejection', record)
  try {
    const { handlers, sent } = driven({
      onQuestion: () => {
        throw new Error('handler failed')
      },
      onError: async () => {
        throw new Error('the async observer failed')
      },
    })
    handlers.message({ type: 'event', event: asked(1, 2) as never })
    await until(() => sent.length === 1, 'the decline')
    assert.deepEqual(JSON.parse(sent[0] as string), { type: 'answer', id: 1, choices: [[], []] })
    await nextMacrotask()
    await nextMacrotask()
    assert.deepEqual(unhandled, [], 'the rejection of the observer was consumed')
  } finally {
    process.off('unhandledRejection', record)
  }
})

test('a failing cleanup does not stop the cleanups after it, and every failure is reported', async () => {
  const ran: string[] = []
  await assert.rejects(
    cleanUp([
      () => {
        ran.push('first')
        throw new Error('one')
      },
      () => {
        ran.push('second')
      },
      async () => {
        ran.push('third')
        throw new Error('three')
      },
    ]),
    (error: unknown) => error instanceof AggregateError && error.errors.length === 2,
  )
  assert.deepEqual(ran, ['first', 'second', 'third'])
})

test('a refusal and the result of the next turn written together by a process go to the right prompts', async () => {
  await withFake('refuse-then-result', async (stand) => {
    const session = open({ command: stand.command, env: stand.env })
    const first = session.prompt('first')
    const second = session.prompt('second')
    // The stand-in writes both in one write. A pipe may deliver them in two chunks, which this also accepts;
    // the test above holds the case of one callback.
    await assert.rejects(within(first, 'the refusal'), InputRefusedError)
    const turn = await within(second, 'the second turn')
    assert.equal(turn.result.reply, 'second')
  })
})

test('text that is not a string is refused before anything is written, and a closed session refuses a send', async () => {
  await withFake('lines', async (stand) => {
    const session = open({ command: stand.command, env: stand.env })
    assert.throws(() => session.send(5 as never), ArgumentError)
    assert.throws(() => session.steer(undefined as never), ArgumentError)
    await within(session.close(), 'the process to end')
    assert.throws(() => session.send('late'), ProcessError)
    assert.deepEqual(stand.stdin(), [])
  })
})

test('a process that ends while the session is open rejects the next turn', async () => {
  await withFake('no-result', async (stand) => {
    const session = open({ command: stand.command, env: stand.env })
    await assert.rejects(within(session.nextTurn(), 'the rejection'), ProcessError)
  })
})

test('a process that ends on a signal while the session drains rejects the next turn with how it ended', async () => {
  await withFake('signal-on-close', async (stand) => {
    const session = open({ command: stand.command, env: stand.env })
    const exit = await within(session.close(), 'the process to end')
    assert.equal(exit.signal, 'SIGTERM')
    await assert.rejects(within(session.nextTurn(), 'the rejection'), (error: unknown) => error instanceof ProcessError && error.signal === 'SIGTERM')
  })
})

test('stdout that closes in the middle of a turn rejects and does not give a half result', async () => {
  await withFake('half-line', async (stand) => {
    const session = open({ command: stand.command, env: stand.env })
    session.send('x')
    await assert.rejects(within(session.nextTurn(), 'the rejection'), (error: Error) => error.name === 'ProtocolError')
  })
})

test('a stderr sink that throws rejects the turn and stops the process, with no result written that could settle the turn first', async () => {
  await withFake('stderr-hang', async (stand) => {
    const session = open({
      command: stand.command,
      env: stand.env,
      onStderr: () => {
        throw new Error('the sink failed')
      },
    })
    await assert.rejects(within(session.nextTurn(), 'the rejection'), /the sink failed/)
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('killing a session stops a process that is mid-turn', async () => {
  await withFake('lines', async (stand) => {
    let onQuestion: () => void = () => undefined
    const asked = new Promise<void>((resolve) => {
      onQuestion = resolve
    })
    const session = open({
      command: stand.command,
      env: stand.env,
      onEvent: (event) => {
        if (event.event === 'question') onQuestion()
      },
    })
    // The stand-in holds the turn open after it writes a question, so the turn is running here.
    session.send('ASK which cache')
    await within(asked, 'the question event')
    const exit = await within(session.kill(), 'the process to end')
    assert.ok(exit.signal !== null || exit.code !== 0)
  })
})
