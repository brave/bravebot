import assert from 'node:assert/strict'
import { test } from 'node:test'
import { ArgumentError, run, startSession, stream } from '../src/index.js'
import { FLAG_OPTIONS, PROCESS_OPTIONS, RUN_OPTION_NAMES, SESSION_ONLY_OPTIONS, SESSION_OPTION_NAMES, runArguments, sessionArguments } from '../src/args.js'
import { fake } from './support/fake.js'

// The command line the library builds is the whole of what it can ask of bravebot. The lists below
// name every option and every flag it can produce, so a new one has to be added on purpose and
// reviewed against CLI-1 (nothing is approved where nobody is asked).
test('the options the library takes are exactly these, and none lowers a permission, vouches for a path or writes the trust map', () => {
  assert.deepEqual(RUN_OPTION_NAMES, [
    'answerShapes', 'command', 'cwd', 'effort', 'env', 'incognito', 'maxRounds', 'maxTokens', 'model', 'noShell', 'onEvent', 'onStderr',
    'outputSchema', 'resume', 'signal', 'systemPrompt', 'tools',
  ])
  assert.deepEqual(SESSION_OPTION_NAMES, [...RUN_OPTION_NAMES, ...SESSION_ONLY_OPTIONS].sort())
  assert.deepEqual([...SESSION_ONLY_OPTIONS], ['trustInputLines', 'onQuestion', 'onError'])
  assert.deepEqual([...PROCESS_OPTIONS], ['command', 'cwd', 'env', 'signal', 'onStderr', 'onEvent'])
  assert.deepEqual(Object.values(FLAG_OPTIONS).sort(), [
    '--answer-shape', '--effort', '--incognito', '--max-rounds', '--max-tokens', '--model', '--no-shell', '--output-schema', '--resume', '--system-prompt', '--tools',
  ])
})

test('a one-shot run builds one --json-stream -p command line and a session builds one --input-format lines command line', () => {
  assert.deepEqual(runArguments('hello', {}), ['--json-stream', '-p', 'hello'])
  assert.deepEqual(sessionArguments({}), ['--json-stream', '--input-format', 'lines'])
})

test('every option becomes its own flag and the prompt is last, whatever order the options were given in', () => {
  const everything = {
    resume: 'rec-1', incognito: true, systemPrompt: 'be brief', noShell: true, tools: ['read_file', 'list_files'],
    maxTokens: 9000, maxRounds: 4, outputSchema: 'verdict.json', effort: 'high', model: 'some/model',
  }
  const expected = [
    '--model', 'some/model', '--effort', 'high', '--output-schema', 'verdict.json', '--max-rounds', '4', '--max-tokens', '9000',
    '--tools', 'read_file,list_files', '--no-shell', '--system-prompt', 'be brief', '--incognito', '--resume', 'rec-1',
  ]
  assert.deepEqual(runArguments('go', everything), ['--json-stream', ...expected, '-p', 'go'])
  assert.deepEqual(sessionArguments(everything), ['--json-stream', '--input-format', 'lines', ...expected])
  assert.deepEqual(sessionArguments({ trustInputLines: true }), ['--json-stream', '--input-format', 'lines', '--trust-input-lines'])
})

// SDK-11. Each definition in `answerShapes` becomes its own `--answer-shape name=path`, in the order
// given, and a value the command line would read otherwise is refused before any process starts.
// Rejects joining the names into one flag, dropping all but one, or passing a name that holds `=`.
test('answerShapes becomes one --answer-shape name=path per definition, and a bad value is refused', () => {
  const answerShapes = { verdict: 'verdict.json', score: 'shapes/score.json' }
  const expected = ['--answer-shape', 'verdict=verdict.json', '--answer-shape', 'score=shapes/score.json']
  assert.deepEqual(runArguments('go', { answerShapes }), ['--json-stream', ...expected, '-p', 'go'])
  assert.deepEqual(sessionArguments({ answerShapes }), ['--json-stream', '--input-format', 'lines', ...expected])
  for (const bad of [
    {}, [], 'verdict=verdict.json', { verdict: '' }, { verdict: '--settings' }, { '-x': 'a.json' }, { 'a=b': 'c.json' }, { verdict: 3 },
  ]) {
    assert.throws(() => runArguments('ok', { answerShapes: bad } as never), ArgumentError, JSON.stringify(bad))
    assert.throws(() => sessionArguments({ answerShapes: bad } as never), ArgumentError, JSON.stringify(bad))
  }
})

test('no command line the library builds holds a flag that lowers a permission, vouches for a path or approves an effect', () => {
  const banned = [
    '--dangerously-skip-permissions', '--accept-edits', '--auto', '--trust-workspace', '--add-dir', '--settings', '--approve-input-lines',
    '--allow', '--yolo', '--locked',
  ]
  const lines = [
    runArguments('go', { model: 'm', tools: ['a'], noShell: true, incognito: true }),
    sessionArguments({ trustInputLines: true, model: 'm', tools: ['a'], noShell: true, incognito: true }),
  ]
  for (const argv of lines) for (const flag of banned) assert.equal(argv.includes(flag), false, flag)
})

test('an option the library does not offer is refused, under any spelling, so it is never ignored or passed on', () => {
  const widening = [
    'acceptEdits', 'accept_edits', 'auto', 'dangerouslySkipPermissions', 'trustWorkspace', 'addDir', 'settings', 'approveInputLines',
    'permissionMode', 'autonomy', 'args', 'argv', 'flags', 'extraArgs', 'onPermission',
  ]
  for (const name of widening) {
    assert.throws(() => runArguments('go', { [name]: true } as never), ArgumentError, name)
    assert.throws(() => sessionArguments({ [name]: true } as never), ArgumentError, name)
  }
})

test('a tools list with a missing slot is refused by both builders and is never written as an empty tool name', () => {
  const sparse: string[] = ['read_file']
  sparse.length = 3
  sparse[2] = 'list_files'
  const onlyHole: string[] = []
  onlyHole.length = 1
  for (const tools of [sparse, onlyHole]) {
    assert.throws(() => runArguments('ok', { tools }), ArgumentError)
    assert.throws(() => sessionArguments({ tools }), ArgumentError)
  }
})

test('a value that starts with a dash is refused before anything is started, so it can never be read as a flag', async () => {
  const stand = fake('echo')
  try {
    await assert.rejects(run('--dangerously-skip-permissions', { command: stand.command, env: stand.env }), ArgumentError)
    await assert.rejects(run('ok', { command: stand.command, env: stand.env, model: '--accept-edits' }), ArgumentError)
    for (const bad of [
      { effort: '-x' }, { outputSchema: '--settings' }, { systemPrompt: '--auto' }, { resume: '--trust-workspace' }, { tools: ['read_file', '--no-shell'] },
    ]) {
      assert.throws(() => runArguments('ok', bad), ArgumentError, JSON.stringify(bad))
      assert.throws(() => sessionArguments(bad), ArgumentError, JSON.stringify(bad))
    }
    assert.throws(() => startSession({ command: stand.command, env: stand.env, model: '-m' }), ArgumentError)
    // The working directory is handed to the process start and not to the command line, and is held to the same rule.
    await assert.rejects(run('ok', { command: stand.command, env: stand.env, cwd: '-project' }), ArgumentError)
    await assert.rejects(run('ok', { command: stand.command, env: stand.env, cwd: '' }), ArgumentError)
    await assert.rejects(run('ok', { command: stand.command, env: stand.env, cwd: 5 as never }), ArgumentError)
    assert.throws(() => startSession({ command: stand.command, env: stand.env, cwd: '--project' }), ArgumentError)
    assert.throws(() => runArguments('ok', { cwd: '-x' }), ArgumentError)
    assert.throws(() => sessionArguments({ cwd: '-x' }), ArgumentError)
    assert.deepEqual(runArguments('ok', { cwd: '/path/to/project' }), ['--json-stream', '-p', 'ok'], 'a valid cwd adds no flag')
    // The command is started and not passed as a flag, and is held to the same rule as every other value.
    for (const command of ['-bravebot', '--version', '', '  ', 5 as never]) {
      await assert.rejects(run('ok', { env: stand.env, command }), ArgumentError, String(command))
      assert.throws(() => stream('ok', { env: stand.env, command }), ArgumentError, String(command))
      assert.throws(() => startSession({ env: stand.env, command }), ArgumentError, String(command))
      assert.throws(() => runArguments('ok', { command }), ArgumentError, String(command))
      assert.throws(() => sessionArguments({ command }), ArgumentError, String(command))
    }
    assert.deepEqual(runArguments('ok', { command: '/usr/local/bin/bravebot' }), ['--json-stream', '-p', 'ok'], 'a valid command adds no flag')
    assert.deepEqual(sessionArguments({ command: 'bravebot' }), ['--json-stream', '--input-format', 'lines'], 'a valid command adds no flag')
    assert.throws(() => runArguments('', {}), ArgumentError)
    assert.throws(() => runArguments('ok', { maxRounds: 0 }), ArgumentError)
    assert.throws(() => runArguments('ok', { maxTokens: 1.5 }), ArgumentError)
    assert.throws(() => runArguments('ok', { tools: [] }), ArgumentError)
    assert.throws(() => runArguments('ok', { tools: ['a,--no-shell'] }), ArgumentError)
    assert.throws(() => runArguments('ok', { model: '  ' }), ArgumentError)
  } finally {
    stand.dispose()
  }
})
