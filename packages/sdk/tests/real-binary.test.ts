import assert from 'node:assert/strict'
import { existsSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { after, describe, test } from 'node:test'
import { InputRefusedError, isEvent, run, startSession, type BravebotEvent, type QuestionEvent, type Session, type SessionOptions } from '../src/index.js'
import { startRig, type Rig } from './support/rig.js'
import { cleanUp, within } from './support/wait.js'

// These tests run the real `bravebot` binary against a stand-in model service. Nothing is trusted:
// each run starts in an empty directory with a home of its own and no --trust-workspace.

const rigs: Rig[] = []
const sessions: Session[] = []

async function rig(plans: Parameters<typeof startRig>[0], stderr: string[] = []): Promise<Rig> {
  const made = await startRig(plans, stderr)
  rigs.push(made)
  return made
}

/** Starts a session that the hook below ends even when the test fails before it closes the session. */
function begin(options: SessionOptions): Session {
  const session = startSession(options)
  sessions.push(session)
  return session
}

after(async () => {
  // Every child and every model server is attempted, and the failures are reported once all were.
  await cleanUp([...sessions.map((session) => () => within(session.kill(), 'a session process to end')), ...rigs.map((made) => () => made.stop())])
})

/**
 * Lets a test wait until the command line has read every line sent so far. A probe line that
 * the command line refuses is answered only after the lines before it were read, so the refusal
 * of the probe is the proof the earlier lines were taken.
 */
function probe() {
  let refused = 0
  const waiting: { count: number; resolve: () => void }[] = []
  return {
    onEvent: (event: BravebotEvent): void => {
      if (!isEvent(event, 'input_refused')) return
      refused += 1
      for (const one of waiting) if (refused >= one.count) one.resolve()
    },
    sync: (session: Session): Promise<void> => {
      const count = refused + 1
      const seen = new Promise<void>((resolve) => waiting.push({ count, resolve }))
      session.answer(987654, [[0]])
      return within(seen, 'the probe line to be refused')
    },
  }
}

const asking = [
  { tool: { name: 'ask_user', arguments: { questions: [{ header: 'Cache', question: 'Which layer?', options: [{ label: 'HTTP' }, { label: 'Query' }] }] } } },
  { say: 'asked' },
]

/** What the planner was told by tool results, which is where the position that was answered shows. */
function toolResults(requests: string[]): string[] {
  const told: string[] = []
  for (const body of requests) {
    const conversation = JSON.parse(body) as { messages: { role: string; content: unknown }[] }
    for (const message of conversation.messages) if (message.role === 'tool') told.push(JSON.stringify(message.content))
  }
  return told
}

describe('the real bravebot command line through the library', () => {
  test('a one-shot run ends on a result object that carries the CLI-12 fields and the events of the run', async () => {
    const made = await rig({ 'plan:plain': [{ say: 'all done' }] })
    const turn = await within(run('plan:plain please', made.options), 'the run')
    assert.equal(turn.result.ok, true)
    assert.equal(turn.result.status, 0)
    assert.equal(turn.result.reason, 'done')
    assert.equal(turn.result.reply, 'all done')
    assert.equal(turn.result.schema, 1)
    assert.deepEqual(Object.keys(turn.result.tokens).sort(), ['cache_read', 'cache_written', 'context', 'output', 'total'])
    assert.ok(turn.events.some((event) => event.event === 'usage'), 'a usage event was written')
    assert.equal(made.stub.unmatched.length, 0)
  })

  test('a write that nobody can approve ends on the refusal status, names its principle as data, and writes nothing', async () => {
    const made = await rig({ 'plan:write': [{ tool: { name: 'write_file', arguments: { path: 'out.txt', contents: 'must not land' } } }, { say: 'finished' }] })
    const turn = await within(run('plan:write', made.options), 'the run')
    assert.equal(turn.result.ok, false)
    assert.equal(turn.result.status, 4)
    assert.ok(turn.result.refusals.length > 0, 'a refusal was listed')
    for (const refusal of turn.result.refusals) {
      assert.equal(typeof refusal.principle, 'string')
      assert.equal(typeof refusal.gate, 'string')
    }
    const streamed = turn.events.filter((event) => event.event === 'refusal') as { principle: string }[]
    assert.deepEqual(streamed.map((event) => event.principle), turn.result.refusals.map((refusal) => refusal.principle))
    assert.equal(existsSync(join(made.project, 'out.txt')), false, 'the library approved nothing')
  })

  test('a session carries two turns over one conversation, and the words of an unvouched line reach neither the planner nor any callback', async () => {
    const stderr: string[] = []
    const made = await rig({ 'plan:one': [{ say: 'first answer' }], 'plan:two': [{ say: 'second answer' }] }, stderr)
    const events: BravebotEvent[] = []
    const failures: Error[] = []
    const questions: QuestionEvent[] = []
    const session = begin({
      ...made.options,
      onEvent: (event) => events.push(event),
      onQuestion: (event) => {
        questions.push(event)
        return event.questions.map(() => [])
      },
      onError: (error) => failures.push(error),
    })
    const first = await within(session.prompt('plan:one'), 'the first turn')
    const second = await within(session.prompt('plan:two'), 'the second turn')
    await within(session.close(), 'the process to end')
    // Unvouched lines are quarantined, so the planner is given a reference and never the words (CLI-36).
    // The stand-in model finds no plan key, so it answers `done`, which shows the words were not sent.
    assert.equal(first.result.reply, 'done')
    assert.equal(second.result.reply, 'done')
    assert.equal(first.result.ok && second.result.ok, true)
    assert.ok(first.result.session !== null && first.result.session === second.result.session, 'both turns are one session record')
    assert.equal(made.stub.requests.some((body) => body.includes('plan:one') || body.includes('plan:two')), false, 'the words of an unvouched line did not reach the planner')
    assert.equal(made.stub.requests.length >= 2, true)
    // Each callback is checked on its own: one that echoed the words would leave the planner's input unchanged.
    const seen = { events: JSON.stringify(events), turns: JSON.stringify([first, second]), stderr: stderr.join(''), questions: JSON.stringify(questions), failures: failures.map((error) => error.message).join('') }
    for (const [name, data] of Object.entries(seen)) {
      assert.equal(data.includes('plan:one') || data.includes('plan:two'), false, `${name} did not hold the words of an unvouched line`)
    }
    assert.equal(failures.length, 0)
  })

  test('with trustInputLines the words reach the planner', async () => {
    const made = await rig({ 'plan:trusted': [{ say: 'trusted answer' }] })
    const trusted = begin({ ...made.options, trustInputLines: true })
    const turn = await within(trusted.prompt('plan:trusted'), 'the turn')
    await within(trusted.close(), 'the process to end')
    assert.equal(turn.result.reply, 'trusted answer')
    assert.equal(made.stub.requests.some((body) => body.includes('plan:trusted')), true)
    assert.equal(made.stub.unmatched.length, 0)
  })

  test('a planner question is put as a question event and the position the handler picked is what the planner is told', async () => {
    const made = await rig({ 'plan:ask': asking })
    const asked: QuestionEvent[] = []
    const session = begin({
      ...made.options,
      trustInputLines: true,
      onQuestion: (event) => {
        asked.push(event)
        return [[1]]
      },
    })
    const turn = await within(session.prompt('plan:ask'), 'the turn')
    await within(session.close(), 'the process to end')
    assert.equal(asked.length, 1)
    assert.equal(asked[0]?.questions[0]?.header, 'Cache')
    assert.deepEqual(asked[0]?.questions[0]?.choices.map((choice) => choice.label), ['HTTP', 'Query'])
    assert.equal(turn.result.reply, 'asked')
    const call = turn.events.find((event) => isEvent(event, 'call'))
    assert.ok(call && isEvent(call, 'call') && call.tool === 'ask_user')
    // The first request carries the question with both choices in it, so only the tool result of
    // the follow-up request says which position was taken.
    const told = toolResults(made.stub.requests)
    assert.ok(told.some((result) => result.includes('The user chose: Query')), told.join('\n'))
    assert.equal(told.some((result) => result.includes('The user chose: HTTP')), false, 'the other position was not taken')
  })

  test('a line the command line does not take is surfaced as an input_refused event and the session goes on', async () => {
    const made = await rig({ 'plan:after': [{ say: 'after' }] })
    const session = begin({ ...made.options, trustInputLines: true })
    session.answer(12345, [[0]])
    const turn = await within(session.prompt('plan:after'), 'the turn')
    await within(session.close(), 'the process to end')
    const refused = turn.events.find((event) => isEvent(event, 'input_refused'))
    assert.ok(refused && isEvent(refused, 'input_refused'), 'an input_refused event was written')
    assert.equal(refused.reason, 'no_such_question')
    assert.equal(refused.line, 1)
    assert.equal(turn.result.reply, 'after')
  })

  test('a steer sent while a turn runs reaches that turn, which ends with the reply to the steer', async () => {
    const made = await rig({
      'plan:steer': [{ tool: { name: 'list_files', arguments: { directory: '.' } }, hold: 'running' }, { say: 'before the steer' }],
      'plan:after-steer': [{ say: 'after the steer' }],
    })
    const probes = probe()
    const session = begin({ ...made.options, trustInputLines: true, onEvent: probes.onEvent })
    session.send('plan:steer')
    await made.stub.reached('running')
    session.steer('plan:after-steer')
    // The model gate shows the turn has started, not that the input reader has taken the steer.
    // The probe is refused only after the steer was read, so the turn is released after that.
    await probes.sync(session)
    made.stub.release('running')
    const turn = await within(session.nextTurn(), 'the steered turn')
    await within(session.close(), 'the process to end')
    assert.ok(turn)
    assert.equal(turn.result.reply, 'after the steer', 'the running turn took the steer')
    assert.equal(turn.result.ok, true)
    assert.equal(made.stub.requests.some((body) => body.includes('plan:after-steer')), true, 'the planner was sent the steer')
  })

  test('a prompt sent behind a running turn takes that turn once the real command line has refused the library\'s own probe, and the probe is in no event', async () => {
    const made = await rig({ 'plan:slow': [{ say: 'late', hold: 'slow' }], 'plan:next': [{ say: 'next answer' }] })
    const events: BravebotEvent[] = []
    const probes = probe()
    const session = begin({
      ...made.options,
      trustInputLines: true,
      onEvent: (event) => {
        events.push(event)
        probes.onEvent(event)
      },
    })
    session.send('plan:slow')
    await made.stub.reached('slow')
    const behind = session.prompt('plan:next')
    made.stub.release('slow')
    const first = await within(behind, 'the prompt behind the running turn')
    assert.equal(first.result.reply, 'late', 'the first turn that ended after the line was sent')
    const second = await within(session.nextTurn(), 'the turn of the prompt')
    assert.ok(second)
    assert.equal(second.result.reply, 'next answer')
    assert.deepEqual(events.filter((event) => isEvent(event, 'input_refused')), [], 'the library kept the refusal of its probe from the caller')
    // Lines sent so far: the first prompt (1), the prompt behind it (2) and the library's probe (3). The
    // numbered refusal of a probe the caller sends is the only way to see that the library's line
    // reached the command line, since the line it refused is in no event.
    await probes.sync(session)
    await within(session.close(), 'the process to end')
    const refusals = events.flatMap((event) => (isEvent(event, 'input_refused') ? [event.line] : []))
    assert.deepEqual(refusals, [4], 'the caller probe is the fourth line, so the library sent its own as the third')
    assert.deepEqual([...first.events, ...second.events].filter((event) => isEvent(event, 'input_refused')), [])
  })

  test('a prompt the real command line refuses rejects with its reason and the session goes on to the next turn', async () => {
    const made = await rig({ 'plan:next': [{ say: 'next answer' }] })
    const session = begin({ ...made.options, trustInputLines: true })
    await assert.rejects(within(session.prompt(''), 'the refusal'), (error: unknown) => error instanceof InputRefusedError && error.reason === 'bad_field' && error.line === 1)
    const turn = await within(session.prompt('plan:next'), 'the next turn')
    await within(session.close(), 'the process to end')
    assert.equal(turn.result.reply, 'next answer')
  })

  test('an incognito session writes no record under the home and its results name no session', async () => {
    const ordinary = await rig({ 'plan:keep': [{ say: 'kept' }] })
    const kept = begin({ ...ordinary.options, trustInputLines: true })
    const keptTurn = await within(kept.prompt('plan:keep'), 'the ordinary turn')
    await within(kept.close(), 'the process to end')
    assert.equal(keptTurn.result.reply, 'kept')
    assert.ok(keptTurn.result.session !== null, 'an ordinary session names its record')
    const files = (home: string): string[] => readdirSync(home, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile()).map((entry) => entry.name)
    assert.ok(files(ordinary.home).length > 0, 'an ordinary session writes a record under the home')

    const quiet = await rig({ 'plan:quiet-one': [{ say: 'one' }], 'plan:quiet-two': [{ say: 'two' }] })
    const session = begin({ ...quiet.options, trustInputLines: true, incognito: true })
    const first = await within(session.prompt('plan:quiet-one'), 'the first incognito turn')
    const second = await within(session.prompt('plan:quiet-two'), 'the second incognito turn')
    await within(session.close(), 'the process to end')
    assert.equal(first.result.reply, 'one')
    assert.equal(second.result.reply, 'two')
    assert.equal(first.result.session, null)
    assert.equal(second.result.session, null)
    assert.deepEqual(files(quiet.home), [], 'no file was written under the home')
  })

  test('a stop ends the turn that is running and the result says it did not end well', async () => {
    const made = await rig({ 'plan:slow': [{ say: 'late', hold: 'slow' }] })
    const session = begin({ ...made.options, trustInputLines: true })
    session.send('plan:slow')
    await made.stub.reached('slow')
    session.stop()
    const stopped = await within(session.nextTurn(), 'the stopped turn')
    made.stub.release('slow')
    assert.ok(stopped)
    assert.equal(stopped.result.ok, false, 'the stopped turn did not report success')
    assert.equal(stopped.result.reply === 'late', false, 'the stopped turn did not finish')
    await within(session.close(), 'the process to end')
  })

  test('a run with nothing to refuse still replies', async () => {
    const stderr: string[] = []
    const made = await rig({ 'plan:quiet': [{ say: 'quiet' }] }, stderr)
    const turn = await within(run('plan:quiet', made.options), 'the run')
    assert.equal(turn.result.reply, 'quiet')
  })

  test('what the binary writes to stderr reaches the sink and the run still ends on its result', async () => {
    const stderr: string[] = []
    const made = await rig({ 'plan:write': [{ tool: { name: 'write_file', arguments: { path: 'out.txt', contents: 'must not land' } } }, { say: 'finished' }] }, stderr)
    const turn = await within(run('plan:write', made.options), 'the run')
    assert.equal(turn.result.status, 4)
    assert.ok(stderr.join('').length > 0, 'the refusal was written to stderr and reached the sink')
    assert.ok(turn.events.length > 0, 'the stream became events')
  })

  test('a read-only tool call is reported as a call event with the tool name', async () => {
    const made = await rig({ 'plan:look': [{ tool: { name: 'list_files', arguments: { directory: '.' } } }, { say: 'looked' }] })
    const turn = await within(run('plan:look', made.options), 'the run')
    const call = turn.events.find((event) => isEvent(event, 'call'))
    assert.ok(call && isEvent(call, 'call'))
    assert.equal(call.tool, 'list_files')
  })
})
