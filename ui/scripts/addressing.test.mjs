/**
 * Addressing one turn to a definition a person picked from the composer's `@` list (ADDRESS-3).
 * The main process's send checks the name against the definition rows the agent's
 * `mentions.offer` returns for the session, and refuses what a window could ask for directly. The
 * send is called with the agent and the other main-process services replaced, since the entry
 * point itself needs Electron.
 */

import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const load = (contents) => {
  const source = buildSync({ stdin: { contents, resolveDir: process.cwd(), loader: 'ts' }, bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
  const module = { exports: {} }
  const electron = { app: { getPath: () => '/nonexistent', getAppPath: () => process.cwd(), isPackaged: false } }
  new Function('require', 'module', 'exports', source)((id) => (id === 'electron' ? electron : require(id)), module, module.exports)
  return module.exports
}

const { sendAddressedTurn } = load(`export { sendAddressedTurn } from './src/main/addressing'`)
const { Summoning } = load(`export { Summoning } from './src/main/summon-turn'`)
const staging = load(`export * from './src/renderer/staging'`)
const { route } = load(`export { route } from './src/renderer/interjecting'`)
const { apply } = load(`export { apply } from './src/renderer/apply'`)

const SESSION = '11111111-1111-4111-8111-111111111111'
const definitionRow = (path, description = null) => ({ path, shownPath: path, written: path, directory: false, kind: 'definition', description, marker: `[@${path}]` })
const fileRow = (path) => ({ path, shownPath: path, written: path, directory: false, kind: 'file', description: null, marker: null })

test("a session.agent event adds the bridge's notice to the transcript as a note", () => {
  for (const [definition, source, notice] of [
    ['lantern', 'recorded', 'Every turn runs under lantern. Type @ and a name to use another agent for one turn.'],
    [null, null, 'The agent lantern no longer exists, so this chat runs without an agent.'],
  ]) {
    const earlier = { kind: 'user', id: 'u-1', text: 'look again' }
    let live = { handle: SESSION, entries: [earlier], turns: {}, running: true }
    apply({ event: 'session.agent', session: SESSION, data: { definition, source, notice } }, (update) => { live = update(live) }, () => {}, () => {})
    assert.equal(live.entries.length, 2)
    assert.equal(live.entries[0], earlier)
    assert.equal(live.entries[1].kind, 'narration')
    assert.equal(live.entries[1].text, notice)
    assert.equal(live.entries[1].agent, definition === null ? 'gone' : 'standing', 'a loss is drawn as a warning')
    assert.equal(live.running, true)
  }
})

/** Services with a fake agent that offers `rows` and records every request. */
function services({ rows = [definitionRow('lantern', 'Lights the way'), definitionRow('reviewer')], owner, hostBot } = {}) {
  const requests = []
  const summoning = new Summoning()
  const adopted = []
  return {
    requests,
    summoning,
    adopted,
    sent: () => requests.filter(([method]) => method === 'turn.send').map(([, params]) => params),
    request: async (method, params) => {
      requests.push([method, params])
      // As the bridge does, only the rows whose names hold the typed word.
      if (method === 'mentions.offer') {
        const typed = params.line.slice(1)
        return { typed, word: params.line, entries: rows.filter((row) => row.path.toLowerCase().includes(typed.toLowerCase())), completes: true }
      }
      if (method === 'turn.send') return { turn: 1 }
      throw new Error(`unexpected ${method}`)
    },
    folderOf: (session) => (session === SESSION ? '/work/site' : undefined),
    ownerOf: () => owner,
    adopt: (session, slug) => adopted.push([session, slug]),
    migrate: async (held) => held,
    host: async () => hostBot ?? null,
    carry: (_session, params) => ({ ...params, files: [] }),
    failure: (error) => ({ code: 'internal', message: String(error) }),
  }
}

test('a name among the offered definition rows sends turn.send addressed to it, with no definition standing in a project chat', async () => {
  const held = services()
  const answer = await sendAddressedTurn(held, SESSION, 'lantern', 'light the path', { shown: '[@lantern] light the path', model: 'm' })

  assert.deepEqual(answer, { ok: { turn: 1 } })
  const [offer] = held.requests
  assert.deepEqual(offer, ['mentions.offer', { session: SESSION, line: '@lantern', cursor: 0, definitions: true }])
  const [sent] = held.sent()
  assert.equal(sent.address, 'lantern')
  assert.equal(sent.prompt, 'light the path')
  assert.equal(sent.shown, '[@lantern] light the path')
  assert.equal(sent.model, 'm')
  assert.equal(sent.session, SESSION)
  assert.equal(typeof sent.messageId, 'string')
  assert.equal('definition' in sent, false)
  // No bot was summoned, so nothing is recorded as a summon.
  assert.equal(held.summoning.has(SESSION), false)
})

test('in a bot’s conversation the bot’s definition stays standing beside the pick', async () => {
  const held = services({ owner: 'ada', hostBot: { slug: 'ada', definition: 'ada', model: 'bot-model' } })
  const answer = await sendAddressedTurn(held, SESSION, 'lantern', 'light the path', { model: 'm' })

  assert.deepEqual(answer, { ok: { turn: 1 } })
  const [sent] = held.sent()
  assert.equal(sent.definition, 'ada')
  assert.equal(sent.address, 'lantern')
  assert.equal(sent.model, 'bot-model')
  assert.deepEqual(held.adopted, [[SESSION, 'ada']])
})

test('a name absent from the definition rows sends nothing and is refused with the rows listed', async () => {
  const held = services()
  const answer = await sendAddressedTurn(held, SESSION, 'ghost', 'boo', {})

  assert.equal(answer.error.code, 'no_such_definition')
  assert.match(answer.error.message, /ghost/)
  // The rows for `@ghost` hold none, so the refusal lists the ones a bare `@` offers.
  assert.match(answer.error.message, /lantern, reviewer/)
  assert.deepEqual(held.requests.filter(([method]) => method === 'mentions.offer').map(([, params]) => params.line), ['@ghost', '@'])
  assert.deepEqual(held.sent(), [])
})

test('a name offered only as a file row is no definition, and sends nothing', async () => {
  const held = services({ rows: [fileRow('notes'), definitionRow('reviewer')] })
  const answer = await sendAddressedTurn(held, SESSION, 'notes', 'read them', {})

  assert.equal(answer.error.code, 'no_such_definition')
  assert.match(answer.error.message, /reviewer/)
  assert.doesNotMatch(answer.error.message, /definitions: .*notes/)
  assert.deepEqual(held.sent(), [])
})

test('an empty or whitespace prompt needs a task and sends nothing', async () => {
  for (const prompt of ['', '   \n\t']) {
    const held = services()
    const answer = await sendAddressedTurn(held, SESSION, 'lantern', prompt, {})

    assert.deepEqual(answer.error, { code: 'needs_a_task', message: '/agent lantern needs a task' })
    assert.deepEqual(held.requests, [])
  }
})

test('a name that is not a slug is a bad request and asks the agent nothing', async () => {
  for (const name of ['Lantern', '../escape', '', 42, null, 'a--b']) {
    const held = services({ rows: [definitionRow(String(name))] })
    const answer = await sendAddressedTurn(held, SESSION, name, 'go', {})

    assert.equal(answer.error.code, 'bad_request')
    assert.deepEqual(held.requests, [])
  }
})

test('no agent running and a session that is not open send nothing', async () => {
  const held = services()
  assert.equal((await sendAddressedTurn({ ...held, request: null }, SESSION, 'lantern', 'go', {})).error.code, 'no_bridge')
  assert.equal((await sendAddressedTurn(held, '22222222-2222-4222-8222-222222222222', 'lantern', 'go', {})).error.code, 'bad_request')
  assert.deepEqual(held.sent(), [])
})

const lantern = { name: 'lantern', description: 'Lights the way', marker: '[@lantern]' }
const reviewerDefinition = { name: 'reviewer', description: null, marker: '[@reviewer]' }
const ada = { slug: 'ada', name: 'Ada', avatar: 'v2:ada' }
const empty = { made: 0, staged: [] }

/** The words `bravebot_mentions` reads as `@` names: whitespace-separated words that start with `@`. */
const atWords = (line) => line.split(/\s+/).filter((word) => word.startsWith('@'))

// The draft and caret a pick leaves are the bridge's (`mentions.take`, tested in Rust). These tests
// give `stageDefinition` and `stageSummon` an answer and check that it is applied as given and that
// the staged items follow it.
test('picking a definition applies the draft and caret the bridge answered, and stages it', () => {
  const answered = { draft: 'ask [@lantern] ', caret: 4 }
  const picked = staging.stageDefinition(empty, lantern, answered)
  // Rejects: a caret taken from the end of the draft instead of the one the bridge gave.
  assert.equal(picked.draft, answered.draft)
  assert.equal(picked.caret, 4)
  assert.deepEqual(atWords(picked.draft), [])
  assert.deepEqual(picked.staging.staged, [{ marker: '[@lantern]', via: 'address', definition: lantern }])
  assert.deepEqual(staging.addressOf(staging.named(picked.staging, picked.draft)), lantern)
  assert.equal(staging.summonOf(staging.named(picked.staging, picked.draft)), null)
})

test('a second definition pick replaces the first from the staging, and takes the draft as answered', () => {
  const first = staging.stageDefinition(empty, lantern, { draft: 'ask [@lantern] ', caret: 15 })
  const second = staging.stageDefinition(first.staging, reviewerDefinition, { draft: 'ask or [@reviewer] ', caret: 19 })
  assert.equal(second.draft, 'ask or [@reviewer] ')
  assert.equal(second.caret, 19)
  assert.deepEqual(second.staging.staged.map((item) => item.definition.name), ['reviewer'])
  assert.deepEqual(staging.addressOf(staging.named(second.staging, second.draft)), reviewerDefinition)
})

test('a bot pick replaces a definition pick, and a definition pick replaces a bot pick', () => {
  const addressed = staging.stageDefinition(empty, lantern, { draft: 'ask [@lantern] ', caret: 15 })
  const summoned = staging.stageSummon(addressed.staging, ada, { draft: 'ask or [@Ada] ', caret: 14 })
  assert.equal(summoned.draft, 'ask or [@Ada] ')
  assert.equal(summoned.caret, 14)
  assert.deepEqual(summoned.staging.staged.map((item) => item.via), ['summon'])
  assert.equal(staging.addressOf(staging.named(summoned.staging, summoned.draft)), null)
  assert.deepEqual(staging.summonOf(staging.named(summoned.staging, summoned.draft)), ada)

  const back = staging.stageDefinition(summoned.staging, lantern, { draft: 'ask or then [@lantern] ', caret: 23 })
  assert.equal(back.draft, 'ask or then [@lantern] ')
  assert.deepEqual(back.staging.staged.map((item) => item.via), ['address'])
  assert.equal(staging.summonOf(staging.named(back.staging, back.draft)), null)
})

// What a pick tells the bridge about the earlier pick (`mentions.take` removes its marker from the
// draft wherever it is). Rejects: sending no earlier marker, so an older pick stays in the draft.
test('the earlier pick’s marker is the staged bot or definition, and nothing else staged', () => {
  assert.equal(staging.earlierMarker([]), null)
  const pasted = staging.stageText(empty, 'one\ntwo\nthree\nfour', 'see ', 4)
  assert.equal(staging.earlierMarker(pasted.staging.staged), null, 'a folded paste is not an earlier pick')
  const first = staging.stageDefinition(pasted.staging, lantern, { draft: 'x [@lantern] ', caret: 13 })
  assert.equal(staging.earlierMarker(first.staging.staged), '[@lantern]')
  const bot = staging.stageSummon(first.staging, ada, { draft: 'x [@Ada] ', caret: 9 })
  assert.equal(staging.earlierMarker(bot.staging.staged), '[@Ada]', 'the bot pick replaced the definition pick')
})

test('a bot’s marker is the one a summon stages', () => {
  assert.equal(staging.summonedMarker(ada), '[@Ada]')
  const bot = staging.stageSummon(empty, ada, { draft: '[@Ada] ', caret: 7 })
  assert.deepEqual(bot.staging.staged.map((item) => item.marker), [staging.summonedMarker(ada)])
})

test('a pick leaves drops, pastes and folded text staged', () => {
  const pasted = staging.stageText(empty, 'one\ntwo\nthree\nfour', 'see ', 4)
  const picked = staging.stageDefinition(pasted.staging, lantern, { draft: `${pasted.draft}[@lantern] `, caret: pasted.draft.length + 11 })
  assert.deepEqual(picked.staging.staged.map((item) => item.via), ['text', 'address'])
  assert.equal(picked.staging.made, pasted.staging.made)
})

test('a line with a definition picked waits for the running turn to end', () => {
  const picked = staging.stageDefinition(empty, lantern, { draft: 'ask [@lantern] ', caret: 15 })
  assert.equal(route({}, staging.named(picked.staging, picked.draft)), 'queue')
  assert.equal(route({}, []), 'interject')
})

test('addressOf is null once the marker is deleted from the draft', () => {
  const picked = staging.stageDefinition(empty, lantern, { draft: 'ask [@lantern] ', caret: 15 })
  const deleted = staging.withoutMarker(picked.draft, '[@lantern]')
  assert.equal(deleted, 'ask ')
  assert.equal(staging.addressOf(staging.named(picked.staging, deleted)), null)
  assert.equal(staging.addressOf([]), null)
})

const transcript = load(`export { userSaid, fromSaid, addressedFor, addressedReplies, summonedReplies, summonedAt } from './src/renderer/transcript'`)

test('a live addressed prompt labels its first reply with the definition and no reply after it', () => {
  const said = transcript.userSaid('[@lantern] light it', undefined, undefined, 'lantern')
  assert.equal(said.addressed, 'lantern')
  assert.equal(transcript.userSaid('plain').addressed, undefined)
  const entries = [
    said,
    { kind: 'assistant', id: 'a1', text: 'first' },
    { kind: 'assistant', id: 'a2', text: 'second' },
    { kind: 'user', id: 'p2', text: 'next', prompt: 1 },
    { kind: 'assistant', id: 'a3', text: 'own' },
  ]
  assert.deepEqual([...transcript.addressedReplies(entries, false)], [['a1', 'lantern']])
  assert.deepEqual([...transcript.summonedReplies(entries)], [])
})

test('the turn that runs is addressed while its prompt is, past lines read into it, and not after a watch', () => {
  const said = transcript.userSaid('light it', undefined, undefined, 'lantern')
  assert.equal(transcript.addressedFor([said]), 'lantern')
  assert.equal(transcript.addressedFor([said, transcript.userSaid('also this', undefined, true)]), 'lantern')
  assert.equal(transcript.addressedFor([said, { kind: 'watch', id: 'w1', text: 'File watch 1: a.txt' }]), undefined)
  assert.equal(transcript.addressedFor([transcript.userSaid('plain')]), undefined)
  assert.equal(transcript.addressedFor([]), undefined)
})

test('a watch after an addressed prompt that got no reply is a turn of its own', () => {
  const entries = [
    transcript.userSaid('[@lantern] light it', undefined, undefined, 'lantern'),
    { kind: 'watch', id: 'w1', text: 'File watch 1: a.txt' },
    { kind: 'assistant', id: 'a1', text: 'own' },
  ]
  assert.deepEqual([...transcript.addressedReplies(entries, false)], [])
})

test('a reopened prompt the driver recorded as addressed for one turn is labelled with the definition', () => {
  const entries = transcript.fromSaid([
    { kind: 'user', text: 'light it', prompt: 0, address: { definition: 'lantern', standing: false } },
    { kind: 'assistant', text: 'lit' },
    { kind: 'user', text: 'and now', prompt: 1 },
    { kind: 'assistant', text: 'planner' },
  ])
  assert.equal(entries[0].addressed, 'lantern')
  assert.deepEqual([...transcript.addressedReplies(entries, false)], [[entries[1].id, 'lantern']])
})

test('a reopened reply from a standing definition is labelled in a project chat and not in a bot’s', () => {
  const entries = transcript.fromSaid([
    { kind: 'user', text: 'hi', prompt: 0, address: { definition: 'lantern', standing: true } },
    { kind: 'assistant', text: 'lit' },
    { kind: 'user', text: 'once', prompt: 1, address: { definition: 'reviewer', standing: false } },
    { kind: 'assistant', text: 'looked' },
    { kind: 'user', text: 'unaddressed', prompt: 2 },
    { kind: 'assistant', text: 'planner' },
    { kind: 'user', text: 'again', prompt: 3, address: { definition: 'lantern', standing: true } },
    { kind: 'watch', number: 1, path: 'a.txt' },
    { kind: 'assistant', text: 'a turn of its own' },
  ])
  // The message itself is drawn as typed: nothing was picked for it.
  assert.equal(entries[0].addressed, undefined)
  const [, lit, , looked] = entries
  assert.deepEqual(Object.fromEntries(transcript.addressedReplies(entries, false)), { [lit.id]: 'lantern', [looked.id]: 'reviewer' })
  assert.deepEqual([...transcript.addressedReplies(entries, true)], [[looked.id, 'reviewer']])
})

test('a live reply from a standing definition is labelled in a project chat and not in a bot’s', () => {
  const done = (turn, reply, address) => ({ event: 'turn.done', session: SESSION, data: { turn, reply, address, archived: 0, notices: [] } })
  // The second has no prompt of its own, as a loop's tick has none.
  let live = { handle: SESSION, summary: {}, entries: [transcript.userSaid('look')], turns: {}, running: true, archived: 0, bot: null }
  for (const message of [
    done(1, 'lit', { definition: 'lantern', standing: true }),
    done(2, 'ticked', { definition: 'lantern', standing: true }),
    done(3, 'answered for one turn', { definition: 'reviewer', standing: false }),
    done(4, 'planner', null),
  ]) apply(message, (update) => { live = update(live) }, () => {}, () => {})
  const replies = live.entries.filter((entry) => entry.kind === 'assistant')
  assert.equal(replies.length, 4)
  assert.deepEqual([...transcript.addressedReplies(live.entries, false)], [[replies[0].id, 'lantern'], [replies[1].id, 'lantern']])
  assert.deepEqual([...transcript.addressedReplies(live.entries, true)], [])
})

test('a standing reply after an addressed prompt that got none is labelled with the standing definition', () => {
  const entries = [
    transcript.userSaid('look', undefined, undefined, 'reviewer'),
    { kind: 'error', id: 'x1', text: 'failed' },
    { kind: 'loop-tick', id: 't1', number: 1, head: 'Loop 1, tick 1', line: 'look', text: 'look' },
    { kind: 'assistant', id: 'a1', text: 'ticked', standing: 'lantern' },
  ]
  assert.deepEqual([...transcript.addressedReplies(entries, false)], [['a1', 'lantern']])
})

test('a reply that answers a summon keeps its bot’s label where the bot’s definition also stands', () => {
  const reopened = transcript.fromSaid([
    { kind: 'user', text: '[@Reviewer] look', prompt: 0, address: { definition: 'reviewer', standing: true } },
    { kind: 'assistant', text: 'looked' },
  ])
  const entries = transcript.summonedAt(reopened, new Map([[0, 'reviewer']]))
  assert.deepEqual([...transcript.addressedReplies(entries, false)], [])
})

test('a reopened prompt a summon record claims keeps its bot’s label and not the definition', () => {
  const reopened = transcript.fromSaid([
    { kind: 'user', text: '[@Reviewer] look', prompt: 0, address: { definition: 'reviewer-def', standing: false } },
    { kind: 'assistant', text: 'looked' },
  ])
  const entries = transcript.summonedAt(reopened, new Map([[0, 'reviewer']]))
  assert.deepEqual([...transcript.summonedReplies(entries)], [[entries[1].id, 'reviewer']])
  assert.deepEqual([...transcript.addressedReplies(entries, false)], [])
})
