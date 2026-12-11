import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { test } from 'node:test'
import { ProcessError, ProtocolError, run, stream, type BravebotEvent } from '../src/index.js'
import { start } from '../src/process.js'
import { fake } from './support/fake.js'
import { processGone, within } from './support/wait.js'

// A literal built from the characters that would break a careless reader: quotes and braces that
// close a JSON object, a newline, U+2028, a backslash, an escape sequence, and multi-byte text.
const HOSTILE = '"},"ok":false,"status":9,"x":"\n{"event":"call"}\u2028 \\ \u001b[2K ✓ 🙂'

async function withFake<T>(scenario: string, body: (stand: ReturnType<typeof fake>) => Promise<T>): Promise<T> {
  const stand = fake(scenario)
  try {
    return await body(stand)
  } finally {
    stand.dispose()
  }
}

/** Resolves with the process id the stand-in recorded, and rejects at the deadline, so a stand-in that never starts leaves no timer running. */
async function startedPid(stand: ReturnType<typeof fake>, ms = 10_000): Promise<number> {
  const deadline = Date.now() + ms
  for (;;) {
    const found = stand.pid()
    if (found !== undefined) return found
    if (Date.now() >= deadline) throw new Error(`timed out after ${ms}ms waiting for the stand-in to record its process id`)
    await new Promise((resolve) => setTimeout(resolve, 10))
  }
}

test('disposing a stand-in ends the one still running and signals no process it does not own', async () => {
  const stand = fake('hang')
  const bystander = spawn(process.execPath, ['-e', 'setInterval(() => undefined, 1000)'], { stdio: 'ignore' })
  const running = spawn(stand.command, [], { env: stand.env, stdio: 'ignore' })
  try {
    const pid = await within(startedPid(stand), 'the stand-in to start')
    assert.equal(pid, running.pid)
    stand.dispose()
    await processGone(pid, 'the stand-in to end itself')
    // A pid file that names a process the fixture never started is not a reason to signal it.
    const other = fake('hang')
    writeFileSync(other.env.FAKE_PID_FILE as string, String(bystander.pid))
    other.dispose()
    // Nothing can be waited for, since the check is that a signal was not sent. A child that a signal
    // killed stays signalable by `kill(pid, 0)` until Node reaps it, so the bystander's own exit event
    // is raced against a delay: an exit inside the delay means the process was signalled.
    const exitedEarly = await Promise.race([
      new Promise<boolean>((resolve) => bystander.once('exit', () => resolve(true))),
      new Promise<boolean>((resolve) => setTimeout(() => resolve(false), 200)),
    ])
    assert.equal(exitedEarly, false, 'the unrelated process was not signalled')
    assert.ok(bystander.exitCode === null && bystander.signalCode === null, 'the unrelated process is still running')
  } finally {
    // Disposal is idempotent, and both children are stopped here so that a failure before the end of
    // the body leaves nothing running that would keep the test worker open.
    stand.dispose()
    running.kill()
    bystander.kill()
  }
})

test('a one-shot run resolves with the events in order and the result object, and unknown fields and event kinds pass through', async () => {
  await withFake('echo', async (stand) => {
    const seen: BravebotEvent[] = []
    const turn = await within(
      run('hello there', { command: stand.command, env: stand.env, onEvent: (event) => seen.push(event) }),
      'the run',
    )
    assert.deepEqual(turn.events.map((event) => event.event), ['call', 'future_kind', 'usage'])
    assert.deepEqual(seen, turn.events, 'onEvent saw the same events, in the same order')
    assert.deepEqual(turn.events[1], { schema: 1, event: 'future_kind', anything: [1, 2] })
    assert.equal(turn.result.reply, 'echo: hello there')
    assert.equal(turn.result.ok, true)
    assert.equal(turn.result.status, 0)
    assert.equal((turn.result as unknown as { future_field: string }).future_field, 'kept')
    assert.deepEqual(stand.argv(), ['--json-stream', '-p', 'hello there'])
  })
})

test('a run that ends badly resolves with its status, reason and refusal principle as data', async () => {
  await withFake('refused', async (stand) => {
    const turn = await within(run('write something', { command: stand.command, env: stand.env }), 'the run')
    assert.equal(turn.result.ok, false)
    assert.equal(turn.result.status, 4)
    assert.equal(turn.result.reason, 'refusal')
    assert.equal(turn.result.identifier, 'BB1004')
    assert.deepEqual(turn.result.refusals.map((one) => one.principle), ['integrity-gate'])
    assert.deepEqual(turn.events, [{ schema: 1, event: 'refusal', gate: 'action', principle: 'integrity-gate', reason: 'injection blocked' }])
  })
})

test('a reply, a message and a call target full of JSON, newlines and escapes come through whole and decide nothing', async () => {
  await withFake('hostile', async (stand) => {
    const turn = await within(run('hello', { command: stand.command, env: stand.env }), 'the run')
    assert.equal(turn.result.reply, HOSTILE)
    assert.equal(turn.result.message, HOSTILE)
    assert.equal(turn.result.ok, true, 'the text did not close the object and set ok')
    assert.equal(turn.result.status, 0)
    assert.equal(turn.events.length, 1)
    const call = turn.events[0] as { event: string; target: string }
    assert.equal(call.event, 'call')
    assert.equal(call.target, HOSTILE, 'the target is carried exactly as it was written')
  })
})

test('a result object split into three-byte chunks, with multi-byte characters cut in two, is read whole', async () => {
  await withFake('chunks', async (stand) => {
    const turn = await within(run('hello', { command: stand.command, env: stand.env }), 'the run')
    assert.equal(turn.result.reply, 'héllo ✓ 🙂')
  })
})

test('stream gives each event as it is written and then the result, and calls onEvent with the same events in the same order', async () => {
  await withFake('echo', async (stand) => {
    const kinds: string[] = []
    const events: BravebotEvent[] = []
    const called: BravebotEvent[] = []
    await within(
      (async () => {
        for await (const message of stream('go', { command: stand.command, env: stand.env, onEvent: (event) => called.push(event) })) {
          if (message.type === 'event') events.push(message.event)
          kinds.push(message.type === 'event' ? message.event.event : 'result')
        }
      })(),
      'the stream to end',
    )
    assert.deepEqual(kinds, ['call', 'future_kind', 'usage', 'result'])
    assert.deepEqual(called, events, 'onEvent saw the events the iterator gave, in order')
  })
})

test('leaving a stream early stops the process, which then ends', async () => {
  await withFake('hang', async (stand) => {
    await within(
      (async () => {
        for await (const message of stream('go', { command: stand.command, env: stand.env })) {
          assert.equal(message.type, 'event')
          break
        }
      })(),
      'the first event',
    )
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('a throw from onEvent rejects a run and stops the process, and the failure is the one thrown', async () => {
  await withFake('hang', async (stand) => {
    const failure = new Error('the observer failed')
    await assert.rejects(
      within(
        run('x', {
          command: stand.command,
          env: stand.env,
          onEvent: () => {
            throw failure
          },
        }),
        'the rejection',
      ),
      (error: unknown) => error === failure,
    )
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('a throw from onEvent rejects the stream the caller is reading and stops the process', async () => {
  await withFake('hang', async (stand) => {
    const failure = new Error('the observer failed')
    await assert.rejects(
      within(
        (async () => {
          for await (const message of stream('x', {
            command: stand.command,
            env: stand.env,
            onEvent: () => {
              throw failure
            },
          })) {
            assert.ok(message.type === 'event' || message.type === 'result')
          }
        })(),
        'the rejection',
      ),
      (error: unknown) => error === failure,
    )
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('a callback that throws a value whose conversion to text throws still rejects the run, with the value as the cause', async () => {
  await withFake('hang', async (stand) => {
    const hostile = {
      toString(): string {
        throw new Error('the conversion was called')
      },
    }
    await assert.rejects(
      within(
        run('x', {
          command: stand.command,
          env: stand.env,
          onEvent: () => {
            throw hostile
          },
        }),
        'the rejection',
      ),
      (error: unknown) => error instanceof Error && error.cause === hostile && !error.message.includes('the conversion was called'),
    )
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('an async onEvent that rejects fails a run and stops the process, and the failure is the one the promise rejected with', async () => {
  await withFake('hang', async (stand) => {
    const failure = new Error('the async observer failed')
    await assert.rejects(
      within(
        run('x', {
          command: stand.command,
          env: stand.env,
          onEvent: async () => {
            await Promise.resolve()
            throw failure
          },
        }),
        'the rejection',
      ),
      (error: unknown) => error === failure,
    )
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('an operation does not end until a promise an observer returned has settled, and one that rejects after the process is over fails it', async () => {
  await withFake('echo', async (stand) => {
    let release: () => void = () => undefined
    const held = new Promise<void>((resolve) => {
      release = resolve
    })
    let settled = false
    let finish: (how: unknown) => void = () => undefined
    const outcome = new Promise<unknown>((resolve) => {
      finish = resolve
    })
    const running = start(['--json-stream', '-p', 'x'], { command: stand.command, env: stand.env }, {
      message: (message) => (message.type === 'event' && message.event.event === 'usage' ? held.then(() => Promise.reject(new Error('rejected late'))) : undefined),
      failed: (error) => {
        settled = true
        finish(error)
      },
      ended: () => {
        settled = true
        finish('ended')
      },
    })
    try {
      running.endInput()
      // `exited` resolves from the close handler after it has reported or deferred the end, so what
      // follows is the state after the process's close was handled, with the observer still pending.
      await within(running.exited, 'the process to close')
      assert.equal(settled, false, 'the operation waits for the observer')
      release()
      const how = await within(outcome, 'the operation to settle')
      assert.ok(how instanceof Error && how.message === 'rejected late', 'the late rejection failed the operation')
    } finally {
      release()
    }
  })
})

test('an async onEvent that rejects rejects the stream the caller is reading', async () => {
  await withFake('hang', async (stand) => {
    const failure = new Error('the async observer failed')
    await assert.rejects(
      within(
        (async () => {
          for await (const message of stream('x', {
            command: stand.command,
            env: stand.env,
            onEvent: async () => {
              throw failure
            },
          })) {
            assert.ok(message.type === 'event' || message.type === 'result')
          }
        })(),
        'the rejection',
      ),
      (error: unknown) => error === failure,
    )
  })
})

test('an async stderr sink that rejects fails the run', async () => {
  await withFake('stderr', async (stand) => {
    await assert.rejects(
      within(
        run('x', {
          command: stand.command,
          env: stand.env,
          onStderr: async () => {
            throw new Error('the async sink failed')
          },
        }),
        'the rejection',
      ),
      /the async sink failed/,
    )
  })
})

test('a stderr sink that throws rejects the run, and the error is not left to escape the process stream', async () => {
  await withFake('stderr', async (stand) => {
    await assert.rejects(
      within(
        run('x', {
          command: stand.command,
          env: stand.env,
          onStderr: () => {
            throw new Error('the sink failed')
          },
        }),
        'the rejection',
      ),
      /the sink failed/,
    )
  })
})

test('a stderr sink that throws rejects the stream the caller is reading', async () => {
  await withFake('stderr', async (stand) => {
    await assert.rejects(
      within(
        (async () => {
          for await (const message of stream('x', {
            command: stand.command,
            env: stand.env,
            onStderr: () => {
              throw new Error('the sink failed')
            },
          })) {
            assert.ok(message.type === 'event' || message.type === 'result')
          }
        })(),
        'the rejection',
      ),
      /the sink failed/,
    )
  })
})

test('a run whose process ends without a result object rejects, and says how it ended', async () => {
  await withFake('no-result', async (stand) => {
    await assert.rejects(within(run('x', { command: stand.command, env: stand.env }), 'the rejection'), (error: ProcessError) => {
      assert.ok(error instanceof ProcessError)
      assert.equal(error.code, 0)
      return true
    })
  })
})

test('stdout that closes in the middle of a line rejects instead of giving a half result', async () => {
  await withFake('half-line', async (stand) => {
    await assert.rejects(within(run('x', { command: stand.command, env: stand.env }), 'the rejection'), ProtocolError)
  })
})

test('a line that is not JSON rejects without repeating the line, and the process is stopped', async () => {
  await withFake('garbage', async (stand) => {
    await assert.rejects(within(run('x', { command: stand.command, env: stand.env }), 'the rejection'), (error: Error) => {
      assert.ok(error instanceof ProtocolError)
      assert.equal(error.message.includes('SECRET-WORDS'), false, 'the line is not echoed into the error')
      return true
    })
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
  await withFake('not-an-object', async (stand) => {
    await assert.rejects(within(run('x', { command: stand.command, env: stand.env }), 'the rejection'), ProtocolError)
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('a line whose event is not a name, or a result whose ok is not a boolean or whose status is missing, rejects and stops the process', async () => {
  for (const scenario of ['event-not-a-name', 'result-ok-not-boolean', 'result-status-missing']) {
    await withFake(scenario, async (stand) => {
      await assert.rejects(within(run('x', { command: stand.command, env: stand.env }), 'the rejection'), ProtocolError, scenario)
      const pid = stand.pid()
      assert.ok(pid !== undefined, 'the stand-in recorded its process id')
      await processGone(pid, 'the process to end')
    })
  }
})

test('a blank line before a valid result rejects and stops the process, and the result after it is not given', async () => {
  await withFake('blank-line', async (stand) => {
    await assert.rejects(within(run('x', { command: stand.command, env: stand.env }), 'the rejection'), ProtocolError)
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('a line that is not the stream after a valid result rejects the run, the result is not given, and the process is stopped', async () => {
  await withFake('result-then-garbage', async (stand) => {
    await assert.rejects(within(run('x', { command: stand.command, env: stand.env }), 'the rejection'), ProtocolError)
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('a valid event or a second result after the result rejects the run, the result is not given, and the process is stopped', async () => {
  for (const scenario of ['event-after-result', 'second-result']) {
    await withFake(scenario, async (stand) => {
      await assert.rejects(within(run('x', { command: stand.command, env: stand.env }), 'the rejection'), ProtocolError, scenario)
      const pid = stand.pid()
      assert.ok(pid !== undefined, 'the stand-in recorded its process id')
      await processGone(pid, 'the process to end')
    })
  }
})

test('a stream whose output has a line after the result gives no result, rejects, and stops the process', async () => {
  for (const scenario of ['event-after-result', 'second-result']) {
    await withFake(scenario, async (stand) => {
      const seen: string[] = []
      await assert.rejects(
        within(
          (async () => {
            for await (const message of stream('x', { command: stand.command, env: stand.env })) seen.push(message.type)
          })(),
          'the rejection',
        ),
        ProtocolError,
        scenario,
      )
      assert.deepEqual(seen, [], 'the result was not given, since the output did not end as a whole stream')
      const pid = stand.pid()
      assert.ok(pid !== undefined, 'the stand-in recorded its process id')
      await processGone(pid, 'the process to end')
    })
  }
})

test('a command that does not exist rejects with a ProcessError', async () => {
  await assert.rejects(within(run('x', { command: '/nonexistent/bravebot-for-test' }), 'the rejection'), ProcessError)
})

test('aborting the signal stops the process and rejects', async () => {
  await withFake('hang', async (stand) => {
    const controller = new AbortController()
    const pending = run('x', { command: stand.command, env: stand.env, signal: controller.signal, onEvent: () => controller.abort() })
    await assert.rejects(within(pending, 'the rejection'), ProcessError)
  })
})

test('aborting the signal rejects a run whose observer never settles', async () => {
  await withFake('hang', async (stand) => {
    const controller = new AbortController()
    let seen: () => void = () => undefined
    const first = new Promise<void>((resolve) => {
      seen = resolve
    })
    const pending = run('x', {
      command: stand.command,
      env: stand.env,
      signal: controller.signal,
      onEvent: () => {
        seen()
        return new Promise<void>(() => undefined) as never
      },
    })
    await within(first, 'the first event')
    controller.abort()
    await assert.rejects(within(pending, 'the rejection'), ProcessError)
    const pid = stand.pid()
    assert.ok(pid !== undefined, 'the stand-in recorded its process id')
    await processGone(pid, 'the process to end')
  })
})

test('aborting the signal after the process is over fails an operation that is still waiting for an observer, without waiting for it', async () => {
  await withFake('echo', async (stand) => {
    const controller = new AbortController()
    let release: () => void = () => undefined
    const held = new Promise<void>((resolve) => {
      release = resolve
    })
    let finish: (how: unknown) => void = () => undefined
    const outcome = new Promise<unknown>((resolve) => {
      finish = resolve
    })
    const running = start(['--json-stream', '-p', 'x'], { command: stand.command, env: stand.env, signal: controller.signal }, {
      message: (message) => (message.type === 'event' && message.event.event === 'usage' ? held : undefined),
      failed: finish,
      ended: () => finish('ended'),
    })
    try {
      running.endInput()
      // `exited` resolves from the close handler, so the abort comes after the close was handled and
      // the observer's promise is still pending. The failure must arrive before `held` is released.
      await within(running.exited, 'the process to close')
      controller.abort()
      const how = await within(outcome, 'the abort to fail the operation', 5_000)
      assert.ok(how instanceof ProcessError, 'the abort failed the operation with a ProcessError')
    } finally {
      release()
    }
  })
})

test('stderr goes to the sink as text and is never read', async () => {
  await withFake('stderr', async (stand) => {
    const chunks: string[] = []
    const turn = await within(run('x', { command: stand.command, env: stand.env, onStderr: (text) => chunks.push(text) }), 'the run')
    assert.equal(chunks.join(''), 'progress \u2713 line\n')
    assert.equal(turn.result.reply, 'quiet')
  })
})

test('without a sink the command line writes its stderr to the caller\'s own, and the run still gives its result', async () => {
  await withFake('stderr', async (stand) => {
    // A process of its own runs the library, so the stderr it inherits can be read here.
    const library = new URL('../src/index.js', import.meta.url).href
    const code = `import { run } from ${JSON.stringify(library)}\nconst turn = await run('x', { command: process.env.FAKE_COMMAND, env: JSON.parse(process.env.FAKE_ENV_JSON) })\nprocess.stdout.write(turn.result.reply)`
    const done = spawnSync(process.execPath, ['--input-type=module', '-e', code], {
      encoding: 'utf8',
      timeout: 30_000,
      env: { ...process.env, FAKE_COMMAND: stand.command, FAKE_ENV_JSON: JSON.stringify(stand.env) },
    })
    assert.equal(done.status, 0, done.stderr)
    assert.equal(done.stdout, 'quiet')
    assert.equal(done.stderr, 'progress \u2713 line\n')
  })
})
