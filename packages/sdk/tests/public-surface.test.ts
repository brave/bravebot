import assert from 'node:assert/strict'
import { test } from 'node:test'
import * as sdk from '../src/index.js'

/** The methods a session has, its own and those of the classes it extends. */
function methodsOfSession(): string[] {
  const names = new Set<string>()
  for (let proto = sdk.Session.prototype; proto !== Object.prototype; proto = Object.getPrototypeOf(proto) as typeof proto) {
    for (const name of Object.getOwnPropertyNames(proto)) if (name !== 'constructor') names.add(name)
  }
  return [...names].sort()
}

// What a caller can reach through the package's entry point. A new export has to be added here on
// purpose. There is no permission handler, no approval option, no trust-map or path-vouching
// function, and no function that sends a line of the caller's own.
const RUNTIME = ['ArgumentError', 'InputRefusedError', 'ProcessError', 'ProtocolError', 'Session', 'isEvent', 'run', 'startSession', 'stream']

test('the package entry point exports only the intended names', () => {
  assert.deepEqual(Object.keys(sdk).sort(), [...RUNTIME].sort())
})

test('nothing in the public surface approves an effect, answers a permission or vouches for a path', () => {
  const names = [...Object.keys(sdk), ...methodsOfSession()]
  assert.equal(names.some((name) => /permission|approve|decide|trust(?!InputLines)|vouch|allow|grant|accept/i.test(name)), false, names.join(','))
})

test('a session offers turns, steers, stops and position answers, and no method that sends a line of the caller', () => {
  assert.deepEqual(methodsOfSession(), ['answer', 'close', 'kill', 'nextTurn', 'prompt', 'send', 'steer', 'stop'])
})

test('the public session constructor takes the options only, so the function that starts the process cannot be replaced', () => {
  assert.equal(sdk.Session.length, 0, 'the constructor has one optional parameter, the options')
  // A second argument is not a launcher: the process that is started is the command named in the options.
  const spy: unknown[] = []
  const launcher = (...given: unknown[]): never => {
    spy.push(given)
    throw new Error('the launcher was called')
  }
  const Construct = sdk.Session as unknown as new (options: object, begin: unknown) => sdk.Session
  const made = new Construct({ command: '/nonexistent/bravebot-for-test' }, launcher)
  assert.equal(spy.length, 0, 'the injected launcher was not used')
  void made.kill()
})

test('internal modules cannot be imported through the package name', async () => {
  for (const path of ['args', 'process', 'lines', 'session', 'session-impl']) {
    await assert.rejects(import(`@brave/bravebot-sdk/dist/src/${path}.js`), { code: 'ERR_PACKAGE_PATH_NOT_EXPORTED' })
  }
})
