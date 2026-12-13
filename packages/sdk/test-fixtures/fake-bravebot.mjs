#!/usr/bin/env node
// A stand-in for the `bravebot` command line that writes what a scenario says, so the library's
// handling of the stream can be tested without a model. FAKE_SCENARIO picks the scenario.
// FAKE_ARGV_FILE receives the command line it was started with, and FAKE_STDIN_FILE each line it read.
import { appendFileSync, existsSync, writeFileSync } from 'node:fs'

const scenario = process.env.FAKE_SCENARIO ?? 'echo'
if (process.env.FAKE_ARGV_FILE) writeFileSync(process.env.FAKE_ARGV_FILE, JSON.stringify(process.argv.slice(2)))
// Every scenario records its process id, so a test can check that the process ended. The process
// also ends itself once that file is gone: the test's cleanup removes the directory, and the process
// that is still running notices, so cleanup never signals a process id that may have been reused.
if (process.env.FAKE_PID_FILE) {
  const pidFile = process.env.FAKE_PID_FILE
  writeFileSync(pidFile, String(process.pid))
  setInterval(() => {
    if (!existsSync(pidFile)) process.exit(0)
  }, 50).unref()
}

const result = (reply, extra = {}) => ({
  schema: 1,
  ok: true,
  status: 0,
  reason: 'done',
  identifier: null,
  message: null,
  reply,
  silent: false,
  model: 'fake',
  agent: null,
  session: null,
  steps: 1,
  tokens: { total: 1, output: 1, context: 1, cache_read: 0, cache_written: 0 },
  calls: [],
  refusals: [],
  notices: [],
  structured: null,
  future_field: 'kept',
  ...extra,
})
const write = (object) => process.stdout.write(`${JSON.stringify(object)}\n`)
const hostile = '"},"ok":false,"status":9,"x":"\n{"event":"call"}\u2028 \\ \u001b[2K ✓ 🙂'

if (scenario === 'echo') {
  const prompt = process.argv[process.argv.indexOf('-p') + 1]
  write({ schema: 1, event: 'call', tool: 'list_files', target: '.', refused: false })
  write({ schema: 1, event: 'future_kind', anything: [1, 2] })
  write({ schema: 1, event: 'usage', tokens: { total: 2, output: 1, context: 1, cache_read: 0, cache_written: 0 } })
  write(result(`echo: ${prompt}`))
} else if (scenario === 'hostile') {
  write({ schema: 1, event: 'call', tool: 'read_file', target: hostile, refused: false })
  write(result(hostile, { message: hostile }))
} else if (scenario === 'refused') {
  write({ schema: 1, event: 'refusal', gate: 'action', principle: 'integrity-gate', reason: 'injection blocked' })
  write(result('', {
    ok: false,
    status: 4,
    reason: 'refusal',
    identifier: 'BB1004',
    refusals: [{ gate: 'action', principle: 'integrity-gate', reason: 'injection blocked' }],
  }))
  process.exitCode = 4
} else if (scenario === 'no-result') {
  write({ schema: 1, event: 'usage', tokens: { total: 2, output: 1, context: 1, cache_read: 0, cache_written: 0 } })
} else if (scenario === 'half-line') {
  process.stdout.write('{"schema":1,"event":"usa')
} else if (scenario === 'garbage') {
  process.stdout.write('this is not json SECRET-WORDS\n')
  setInterval(() => undefined, 1000)
} else if (scenario === 'not-an-object') {
  process.stdout.write('[1,2]\n')
  setInterval(() => undefined, 1000)
} else if (scenario === 'event-not-a-name') {
  process.stdout.write('{"schema":1,"event":1}\n')
  setInterval(() => undefined, 1000)
} else if (scenario === 'result-ok-not-boolean') {
  process.stdout.write(`${JSON.stringify(result('x', { ok: 'yes' }))}\n`)
  setInterval(() => undefined, 1000)
} else if (scenario === 'result-status-missing') {
  const { status: _status, ...rest } = result('x')
  process.stdout.write(`${JSON.stringify(rest)}\n`)
  setInterval(() => undefined, 1000)
} else if (scenario === 'result-then-garbage') {
  // A valid result followed by a line that is not the stream: the whole stream is held to SDK-5, so the run is to fail and stop the process.
  process.stdout.write(`${JSON.stringify(result('before the bad line'))}\nthis is not json\n`)
  setInterval(() => undefined, 1000)
} else if (scenario === 'event-after-result') {
  // A valid result followed by a valid event: the result is the last line of a one-shot stream (CLI-24).
  process.stdout.write(`${JSON.stringify(result('before the event'))}\n${JSON.stringify({ schema: 1, event: 'usage', tokens: { total: 1 } })}\n`)
  setInterval(() => undefined, 1000)
} else if (scenario === 'second-result') {
  // Two valid results: the second is not the stream of a one-shot run.
  process.stdout.write(`${JSON.stringify(result('first'))}\n${JSON.stringify(result('second'))}\n`)
  setInterval(() => undefined, 1000)
} else if (scenario === 'blank-line') {
  // A blank line before a valid result: the line is not the stream, so the run is to fail and stop the process.
  process.stdout.write(`\n${JSON.stringify(result('after the blank line'))}\n`)
  setInterval(() => undefined, 1000)
} else if (scenario === 'refuse-then-result') {
  // Writes the refusal of the first line and the result of the second in one chunk, once both are read.
  let seen = 0
  let held = ''
  process.stdin.setEncoding('utf8')
  process.stdin.on('data', (chunk) => {
    held += chunk
    const parts = held.split('\n')
    held = parts.pop() ?? ''
    for (const _part of parts) {
      seen += 1
      if (seen === 2) {
        process.stdout.write(
          `${JSON.stringify({ schema: 1, event: 'input_refused', line: 1, reason: 'bad_field' })}\n${JSON.stringify(result('second'))}\n`,
        )
      }
    }
  })
} else if (scenario === 'hang') {
  write({ schema: 1, event: 'call', tool: 'list_files', target: '.', refused: false })
  setInterval(() => undefined, 1000)
} else if (scenario === 'stderr') {
  process.stderr.write('progress \u2713 line\n')
  write(result('quiet'))
} else if (scenario === 'stderr-hang') {
  // Writes to stderr and then stays alive with no result, so a sink that throws is the only thing that can end the turn.
  process.stderr.write('progress \u2713 line\n')
  setInterval(() => undefined, 1000)
} else if (scenario === 'chunks') {
  const text = `${JSON.stringify(result('héllo ✓ 🙂'))}\n`
  const bytes = Buffer.from(text, 'utf8')
  let at = 0
  const timer = setInterval(() => {
    process.stdout.write(bytes.subarray(at, at + 3))
    at += 3
    if (at >= bytes.length) clearInterval(timer)
  }, 2)
} else if (scenario === 'signal-on-close') {
  // Ends on a signal when its input closes, as a process killed while it drains its turns does.
  process.stdin.resume()
  process.stdin.on('end', () => process.kill(process.pid, 'SIGTERM'))
  setInterval(() => undefined, 1000)
} else if (scenario === 'lines') {
  // Reads the lines of CLI-36: a prompt gets a result, a prompt naming ASK asks a question first.
  let turn = 0
  let questionId = 0
  const waiting = []
  const pending = []
  let lineNumber = 0
  const refuse = (reason) => write({ schema: 1, event: 'input_refused', line: lineNumber, reason })
  // Lines end at \n only, as in CLI-36: readline would also split at U+2028.
  let buffered = ''
  process.stdin.setEncoding('utf8')
  process.stdin.on('data', (chunk) => {
    buffered += chunk
    const parts = buffered.split('\n')
    buffered = parts.pop() ?? ''
    for (const part of parts) onLine(part)
  })
  const onLine = (line) => {
    if (process.env.FAKE_STDIN_FILE) appendFileSync(process.env.FAKE_STDIN_FILE, `${line}\n`)
    lineNumber += 1
    let object
    try {
      object = JSON.parse(line)
    } catch {
      refuse('not_json')
      return
    }
    if (object.type === 'prompt') {
      // As the command line does, an empty text is no turn.
      if (typeof object.text !== 'string' || object.text === '') {
        refuse('bad_field')
        return
      }
      if (object.text.includes('REFUSE-QUEUE')) {
        refuse('too_much_waiting')
        return
      }
      pending.push(object.text)
      if (pending.length === 1) next()
    } else if (object.type === 'answer') {
      const at = waiting.findIndex((one) => one === object.id)
      if (at < 0) {
        refuse('no_such_question')
        return
      }
      if (!Array.isArray(object.choices) || object.choices.some((one) => !Array.isArray(one))) {
        refuse('bad_field')
        return
      }
      waiting.splice(at, 1)
      turn += 1
      write(result(`answered ${JSON.stringify(object.choices)}`))
      pending.shift()
      next()
    } else if (object.type === 'stop') {
      write(result('', { ok: false, status: 1, reason: 'stopped' }))
    } else {
      refuse('unknown_type')
    }
  }
  const next = () => {
    const text = pending[0]
    if (text === undefined) return
    if (text.includes('ASK')) {
      questionId += 1
      waiting.push(questionId)
      write({
        schema: 1,
        event: 'question',
        id: questionId,
        questions: [
          { header: 'Cache', question: 'Which layer?', choices: [{ label: 'HTTP', detail: null }, { label: 'Query', detail: 'db' }], multiple: false },
          { header: 'Scope', question: 'Which?', choices: [], multiple: true },
        ],
      })
      return
    }
    turn += 1
    write(result(`Reply ${turn} to: ${text}`))
    pending.shift()
    next()
  }
} else {
  process.stderr.write(`unknown scenario ${scenario}\n`)
  process.exitCode = 70
}
