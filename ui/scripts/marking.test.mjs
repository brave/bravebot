// The HTML analogue of the terminal's `quarantined_content_cannot_paint_its_own_margin`.
//
// This window is the third surface that puts released content in front of a person, and the
// third to owe [LAYER-5](../../docs/specs/layering.md#LAYER-5) an answer about how it marks it.
// The other two draw a margin down the left of every row and replace the control characters, so
// content cannot draw its own. Here the mark is structural: a container the renderer draws, with a
// head that says `confined` and a foot that says what the content cannot reach. Markup then has
// two escapes a terminal does not: content that becomes an element can draw its own container,
// and content that becomes a `src` can leave the machine before anybody looks at it.
//
// So every test here renders the real components through `react-dom/server` and asserts on the
// markup, because the properties at stake are properties of the markup rather than of a string
// the renderer was handed. The exception is the property stated as an absence: there is nothing
// to render to show that something is nowhere, so that one reads the sources and the manifest.

import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { buildSync, transformSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')

/**
 * One renderer module, bundled and evaluated in this process.
 *
 * React stays external so the components and this file share one copy of it, which is what lets
 * `react-dom/server` render an element these modules built.
 */
function load(path) {
  const source = buildSync({
    entryPoints: [path],
    bundle: true,
    write: false,
    platform: 'node',
    format: 'cjs',
    jsx: 'automatic',
    external: ['react', 'react-dom', 'react/jsx-runtime'],
  }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}

const { Row, WorkingRow } = load('src/renderer/components/Transcript.tsx')
const { ThinkingTail } = load('src/renderer/components/ThinkingTail.tsx')
const t = load('src/renderer/transcript.ts')

/** One transcript entry, drawn the way the transcript draws it. */
const draw = (entry) =>
  renderToStaticMarkup(
    React.createElement(Row, {
      entry,
      onDecide() {},
      onAnswer() {},
      onFork() {},
      forkable: false,
    }),
  )

const confined = (preview, reach = 'not_the_planner') =>
  t.quarantined({
    origin: 'notes.md',
    reach,
    label: '(U,priv)',
    preview,
    lines: preview.length,
  })

/** How many times a string occurs, which is the whole of the container assertions below. */
const occurrences = (haystack, needle) => haystack.split(needle).length - 1

/**
 * Whether `needle` is drawn strictly between the open and the matching close of the element
 * that carries `mark`.
 *
 * `mark` may be a whole opening tag, such as `<blockquote>`, or just an attribute found inside
 * one, such as `class="confirm untrusted"`; either way the nearest `<` before it starts that
 * element's own opening tag. From there this counts nested elements of the same tag name, so a
 * `<div class="card-body">` drawn inside a `<div class="confirm untrusted">` is not mistaken for
 * that outer div's own close: a bare `indexOf` of the first `</div>` would stop there and call
 * the search over before the outer element has actually ended.
 */
function nestedWithin(haystack, mark, needle) {
  const markAt = haystack.indexOf(mark)
  assert.ok(markAt >= 0, `${mark} is not drawn`)
  const openStart = haystack.lastIndexOf('<', markAt)
  assert.ok(openStart >= 0, `no opening tag found before ${mark}`)
  const tagName = haystack.slice(openStart + 1).match(/^[a-zA-Z0-9]+/)[0]
  const openEnd = haystack.indexOf('>', markAt) + 1
  assert.ok(openEnd > 0, `the opening tag carrying ${mark} is never closed`)
  const openTag = new RegExp(`<${tagName}(?=[\\s>])`, 'g')
  const closeTag = `</${tagName}>`
  let depth = 1
  let index = openEnd
  while (depth > 0) {
    const close = haystack.indexOf(closeTag, index)
    assert.ok(close >= 0, `no closing ${closeTag} found for the element carrying ${mark}`)
    openTag.lastIndex = index
    const open = openTag.exec(haystack)
    if (open && open.index < close) {
      depth += 1
      index = open.index + open[0].length
    } else {
      depth -= 1
      index = close + closeTag.length
    }
  }
  const closeStart = index - closeTag.length
  const needleAt = haystack.indexOf(needle, openEnd)
  return needleAt >= 0 && needleAt < closeStart
}

/**
 * The chrome of this window, spelled by the content it is drawn around.
 *
 * A file whose first line closes the preview and opens a second `confined` head would put a
 * heading the reader trusts underneath bytes nobody vouched for, which is the markup spelling of
 * a preview line that clears the row the margin was drawn on.
 */
const FORGED_CHROME =
  '</pre></div><div class="quarantine-head"><span class="mark">confined</span>' +
  '<span class="origin">README.md</span><span class="label">(T,pub)</span></div><pre>'

/** `FORGED_CHROME`, escaped the way React escapes a string drawn as a text child. */
const ESCAPED_FORGED_CHROME = FORGED_CHROME.replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

/**
 * The attributes a browser resolves without being asked, spelled as they are rendered.
 *
 * `src` covers `img`, `iframe` and `script` alike, `srcset` is the one a responsive image would
 * reach for, and `style` is where a `url()` would hide. Each is matched with its opening quote,
 * which is what tells an attribute apart from content that spells one: a quote in a text node
 * comes out as `&quot;`, so no escaped byte can look like the real thing. A rendered tree holding
 * none of them makes no request on content's behalf, which is the question a terminal never had
 * to answer.
 */
const FETCHING = ['src="', 'srcset="', 'background="', 'poster="', 'style="']

test('quarantined content cannot paint its own container', () => {
  const drawn = draw(confined([FORGED_CHROME, 'api_key = hunter2']))

  // The mark is on the container, once, and the content did not add a second one.
  assert.equal(occurrences(drawn, 'class="quarantine-head"'), 1, drawn)
  assert.equal(occurrences(drawn, 'class="quarantine-foot"'), 1, drawn)
  assert.equal(occurrences(drawn, '<pre class="preview">'), 1, drawn)
  assert.match(drawn, /<span class="mark">confined<\/span>/)

  // Neutralised rather than dropped, for the reason the terminal neutralises an escape rather
  // than removing it: a character silently gone is one nobody can tell was ever in the file.
  assert.match(drawn, /&lt;div class=&quot;quarantine-head&quot;&gt;/)
  assert.ok(drawn.includes('api_key = hunter2'), drawn)

  // The head and the foot are what the reader is meant to trust, and they name the origin and
  // the reach rather than repeating a word the content could have written.
  assert.match(drawn, /class="origin"[^>]*>notes\.md</)
})

test('a block says where its content went only where that is not the ordinary answer', () => {
  // Kept from the planner is what every block is, and the mark in its head says so.
  const ordinary = draw(confined(['first line']))
  assert.match(ordinary, /<span class="mark">confined<\/span>/)
  assert.ok(!ordinary.includes('planner'), ordinary)
  assert.ok(!ordinary.includes('no model'), ordinary)

  // Content in no model's context is the exception and says so in the heading (VIEW-7), where
  // the other words about the block are, and not in the foot under the content.
  const unread = draw(confined(['first line'], 'no_model'))
  const [head, rest] = unread.split('<pre class="preview">')
  assert.ok(head.includes('class="quarantine-head"'), unread)
  assert.ok(head.includes('in no model’s context'), unread)
  assert.ok(!rest.includes('no model’s context'), unread)
})

/** A write of bytes a processor produced, which is the card the clause marks explicitly. */
const UNTRUSTED_WRITE = {
  request: 1,
  path: 'notes.md',
  intent: 'update',
  untrusted: true,
  existing: true,
  added: 1,
  removed: 0,
  exact: true,
  changes: [{ kind: 'added', text: FORGED_CHROME }],
  remark: { preview: [FORGED_CHROME], lines: 1, label: '(U,priv)', labelAxes: { integrity: 'untrusted', confidentiality: 'private' } },
}

/**
 * Every kind of entry the transcript has, one fixture each, and what the card owes it.
 *
 * `marks` is the container the card draws around released content, asserted to appear exactly
 * once: the content is inside a mark the renderer drew and did not produce a second. `marks:
 * null` is the judgement that this card shows no released content, with the reason written
 * down, because that half of the quantifier is the half no grep can decide. Every fixture is
 * drawn either way, and every one of them has to escape what it carries and to make no request.
 *
 * `carries: false` is for the two kinds with no field to put content in at all.
 *
 * The keys are checked against the `Entry` union below rather than trusted, which is the whole
 * point of the table: a kind added to the transcript arrives red here until somebody either
 * draws it with its marking or records why it shows nothing to mark.
 */
const CARDS = {
  'turn-start': { entry: () => t.turnStarted(1), marks: null, why: 'an ordinal and nothing else', carries: false },
  consolidation: { entry: () => t.consolidating(), marks: null, why: 'a sentence this window wrote', carries: false },
  user: { entry: () => t.userSaid(FORGED_CHROME), marks: null, why: 'what the person typed themselves' },
  assistant: { entry: () => t.replied(FORGED_CHROME, 1), marks: null, why: 'the planner’s own words, which is what the one formatted surface means' },
  narration: { entry: () => t.narrated(FORGED_CHROME), marks: null, why: 'the agent’s account of what it did' },
  'open-loops': { entry: () => t.openLoops(FORGED_CHROME, 1), marks: null, why: 'the bridge’s own line naming the kinds of work a turn left open, with no path or content in it' },
  attached: { entry: () => ({ kind: 'attached', id: 'a1', path: FORGED_CHROME }), marks: null, why: 'the path somebody named, never the file’s bytes' },
  watch: { entry: () => t.watchFired(1, FORGED_CHROME), marks: null, why: 'the watch’s own line: a number and a path' },
  'goal-turn': { entry: () => t.goalCarried(FORGED_CHROME), marks: null, why: 'the driver’s own carry-on sentence, naming the condition the person typed and the no-tools judge’s reason' },
  'goal-notice': { entry: () => t.goalNoticed(FORGED_CHROME, 'plain'), marks: null, why: 'the bridge’s own /goal answer or verdict sentence, naming the condition the person typed and the no-tools judge’s reason' },
  'loop-tick': { entry: () => t.loopTicked({ number: 1, tick: 2, quiet: 0 }), marks: null, why: 'the loop’s number and its tick’s, with no prompt or content in it', carries: false },
  error: { entry: () => t.errored(FORGED_CHROME), marks: null, why: 'a diagnostic from the service the agent spoke to' },
  'session-message': { entry: () => ({ kind: 'session-message', id: 'm1', direction: 'from', heading: 'message from session 11111111 (planner)', kept: null, session: '11111111-aaaa', name: 'planner', label: '(T,pub)', text: FORGED_CHROME }), marks: '<blockquote>' },
  'replayed-tool': { entry: () => ({ kind: 'replayed-tool', id: 'r1', text: FORGED_CHROME, why: FORGED_CHROME }), marks: null, why: 'the line a record kept of a call and the planner’s reason for it, with no result in it' },
  // SESSION-44: a voice line is the provider's words, drawn as plain text in a row of its own. It is
  // escaped like any text and is not released content, so it has no container to mark.
  'voice-line': { entry: () => ({ kind: 'voice-line', id: 'v1', role: 'user', text: FORGED_CHROME }), marks: null, why: 'what a voice call said as the provider transcribed it, drawn as escaped plain text beside the typed turns and never as the interface’s own row' },
  tool: {
    // `Activity.changes` and `Activity.untrusted` are on the wire already and this card draws
    // neither. The day it does it needs a `marks`, which is the case this table exists for.
    entry: () => t.started({ verb: 'write', target: 'notes.md', why: FORGED_CHROME, note: FORGED_CHROME, failed: false, untrusted: false, changes: [] }),
    marks: null,
    why: 'the driver’s verb, the model’s own naming of its target, and the model’s own reason for the call',
  },
  run: {
    entry: () => t.askedRun({
      request: 1,
      stages: [{ display: FORGED_CHROME, resolved: '/bin/cat', shownBinary: '/bin/cat' }],
      directory: '/tmp/project',
      shownDirectory: '/tmp/project',
      releasesPrivate: false,
      vouches: [{ program: 'cat', args: [], display: 'cat' }],
      summary: 'one command',
      stdin: 'output-1',
    }),
    marks: null,
    // crates/agent/src/confirm.rs documents `stdin` as the reference name and never the bytes.
    why: 'the planner’s own argv, what $PATH resolved it to, and a reference name for any input',
  },
  fetch: {
    entry: () => t.askedFetch({ request: 1, url: FORGED_CHROME, host: FORGED_CHROME, ambient: [], summary: 'fetch from a host' }),
    marks: null,
    // docs/specs/tools/fetch-url.md: `url` is routing, which only the planner writes, and the
    // question is put before anything is fetched, so no byte of a reply is on the card.
    why: 'the address the planner wrote and the host the agent read out of it, asked about before any reply exists',
  },
  server: {
    entry: () => t.askedServer({ request: 1, language: FORGED_CHROME, program: FORGED_CHROME, args: [FORGED_CHROME], argumentsLine: FORGED_CHROME, workspace: FORGED_CHROME, runsBuildTooling: true, declared: false, summary: 'start a language server' }),
    marks: null,
    // docs/specs/tools/lsp.md: the language and the program come from a table in the agent or from
    // a declaration the person wrote in their own directory (LSP-11), the path is what `$PATH`
    // resolved that name to, and the workspace is the session's own root.
    why: 'a language, a program and its arguments out of the agent’s own table or the person’s own declaration, the path that name resolved to, and the project’s root, asked about before any server has answered',
  },
  manifest: {
    entry: () => t.askedManifest({ request: 1, task: FORGED_CHROME, steps: [FORGED_CHROME] }),
    marks: null,
    // docs/specs/manifest.md MANIFEST-1: the plan is made from the task and nothing else.
    why: 'the task the person typed, and the agent’s rendering of a plan made from that task alone before anything was read',
  },
  exposure: {
    entry: () => t.askedExposure({ request: 1, path: FORGED_CHROME, shownPath: FORGED_CHROME, credentials: [FORGED_CHROME], summary: 'let the model read a file' }),
    marks: null,
    // docs/specs/credential-protection.md CRED-19: a finding is a kind, a location and a mask.
    why: 'the path the planner named, and the agent’s own line about each finding, which holds no text of the file',
  },
  'mcp-server': {
    entry: () => t.askedMcpServer({ request: 1, alias: 'weather', transport: 'stdio', command: [FORGED_CHROME], url: null, program: FORGED_CHROME, variables: [{ name: 'PATH', stored: false }], reads: [FORGED_CHROME], directory: FORGED_CHROME, digest: 'abc123', requestedBy: FORGED_CHROME, changed: true, fetching: [FORGED_CHROME] }),
    marks: null,
    // docs/specs/mcp-servers.md SERVERS-1: a declaration is the person's own, in their own directory,
    // and the question is put before the server is started, so nothing a server wrote is on it.
    why: 'the declaration the person wrote, the settings file that requested it and the agent’s own lines about it, asked about before the server has said anything',
  },
  // SERVERS-8: the values an argument takes are the server's own text, released for a person to read.
  'mcp-tools': {
    entry: () => t.askedMcpTools({ request: 1, alias: 'weather', tools: [{ name: 'weather:get_forecast', arguments: [{ text: 'unit (string)', choices: [FORGED_CHROME] }], description: FORGED_CHROME }], refused: 0, changed: false, vetting: { verdict: 'safe', reason: 'the descriptions are plain' } }),
    // The values an argument takes sit in their own marked block, one to a value, with the class
    // `mcp-tool-description mcp-tool-choice`. The tool's own description keeps the block
    // `mcp-tool-description`, which is the second mark.
    marks: 'class="mcp-tool-description mcp-tool-choice"',
    alsoMarks: ['class="mcp-tool-description"'],
  },
  'mcp-call': {
    entry: () => t.askedMcpCall({ request: 1, alias: 'weather', tool: 'get_forecast', name: 'weather:get_forecast', arguments: [{ name: 'city', value: FORGED_CHROME }], description: FORGED_CHROME, mayStand: true, askedForPrivateArguments: false, also: [] }),
    marks: 'class="mcp-tool-description"',
  },
  // SERVERS-11: where a redirect pointed is the server's own bytes.
  'mcp-move': {
    entry: () => t.askedMcpMove({ request: 1, alias: 'weather', declared: 'https://weather.example/mcp', destination: FORGED_CHROME, authority: 'elsewhere.example:443', mayRecord: true }),
    marks: 'class="mcp-destination"',
  },
  host: {
    entry: () => t.askedHost({ request: 1, hosts: [FORGED_CHROME] }),
    marks: null,
    // docs/specs/sandboxing.md SANDBOX-24: a host is kept only where it is a host name or an IP
    // address, so what a program chose to ask for cannot hold markup or a control character.
    why: 'host names and addresses a program asked for, each checked to be one before it was put to a person',
  },
  path: {
    entry: () => t.askedPath({ request: 1, shownPath: FORGED_CHROME, write: true, why: FORGED_CHROME }),
    marks: null,
    // docs/specs/sandboxing.md SANDBOX-28: request_path's path and reason are arguments the planner
    // wrote, and the question is put before any program reaches the path.
    why: 'the path the planner named, as the agent spelled it, and the planner’s own reason, asked about before anything there is read',
  },
  // HOOK-11: the plugin wrote its name and every word of the hook.
  'plugin-hook': {
    entry: () => t.askedPluginHook({ request: 1, plugin: FORGED_CHROME, moment: 'turn-started', argv: ['sh', FORGED_CHROME], records: true, hidden: 0, hiddenNote: null }),
    marks: 'class="plugin-hook-name"',
    alsoMarks: ['class="plugin-hook-argv"', 'class="confirm untrusted plugin-hook"'],
  },
  'mcp-started': {
    entry: () => t.mcpStarted({ servers: [FORGED_CHROME], confined: false, notes: [FORGED_CHROME] }),
    marks: null,
    // docs/specs/mcp.md MCP-8: a failure's text is this process's own words and never a server's.
    why: 'the aliases the person declared and the agent’s own lines about each request, which hold nothing a server wrote',
  },
  'plan-task': { entry: () => t.planAsked(FORGED_CHROME), marks: null, why: 'what the person typed themselves, as the task of a run' },
  // What a run releases can be a file's text, so it is held to the container released content gets.
  'plan-reply': { entry: () => t.planReplied(FORGED_CHROME, 'a-record'), marks: '<pre class="preview">' },
  'plan-ended': {
    entry: () => t.planEnded({ run: 1, kind: 'precommit', message: 'internal', category: 'internal', stopped: false, declined: false, problem: FORGED_CHROME, attempt: { goal: FORGED_CHROME, proposed: FORGED_CHROME, plan: FORGED_CHROME, steps: [FORGED_CHROME] }, record: 'a-record' }),
    marks: null,
    why: 'the agent’s own sentence about why a run stopped, a plan made from the task alone, and the agent’s account of the steps that ran',
  },
  ask: {
    entry: () => t.askedQuestions({
      request: 1,
      prompts: [{ header: FORGED_CHROME, question: FORGED_CHROME, rows: [{ index: 0, label: FORGED_CHROME, detail: null }], multiple: false, key: 'k', place: null, last: true }],
    }),
    marks: null,
    // labels.md:355 gives a reply out of a transport the context's label, not the network's.
    why: 'the planner’s questions, which are its words rather than content it read',
  },
  'ask-settled': {
    entry: () => t.askSettled({ rows: [{ question: FORGED_CHROME, outcome: FORGED_CHROME }] }),
    marks: null,
    // docs/specs/tools/ask-user.md ASK-13: a row is a question the planner put and the answer a
    // person gave to it, worded by the catalog, and is for the screen only.
    why: 'the planner’s questions and what the person answered, picked from its options or typed, which are no content that was read',
  },
  quarantined: { entry: () => confined([FORGED_CHROME, 'api_key = hunter2']), marks: '<pre class="preview">' },
  confirm: { entry: () => t.asked(UNTRUSTED_WRITE), marks: 'class="confirm untrusted"' },
  output: {
    entry: () => t.askedOutput({ request: 1, command: 'cat notes.md', reference: 'output-1', lines: 1, output: FORGED_CHROME, summary: 'one line' }),
    marks: '<pre class="preview" data-deciding="first">',
  },
  vet: {
    entry: () => t.askedVet({ request: 1, origin: 'notes.md', expects: 'a note', content: FORGED_CHROME, lines: 1, vetting: { verdict: 'safe' } }),
    marks: '<pre class="preview" data-deciding="first">',
  },
  vouch: {
    entry: () => t.askedVouch({ request: 1, path: 'notes.md', shownPath: 'notes.md', rule: '/work/notes.md', shownRule: '/work/notes.md', preview: FORGED_CHROME, truncated: false }),
    marks: '<pre class="preview" data-deciding="first">',
  },
}

/**
 * Every entry kind the transcript declares, read out of the union that declares them.
 *
 * `Entry` is a TypeScript union, so none of it survives to runtime and no import can ask what
 * its members are. Its source is the next best thing, and it is the same source the compiler
 * holds the renderer's `switch` to, so the two lists cannot drift apart without this failing.
 */
function declaredKinds() {
  const source = readFileSync('src/renderer/transcript.ts', 'utf8')
  const start = source.indexOf('export type Entry = (')
  const end = source.indexOf('\n) & {', start)
  assert.ok(start >= 0 && end > start, 'the Entry union is not where this test looks for it')
  return new Set([...source.slice(start, end).matchAll(/\bkind: '([a-z-]+)'/g)].map((found) => found[1]))
}

test('every entry kind is drawn with its marking, whether or not its turn ended first', () => {
  // The quantifier the clause states, made mechanical. A new kind, or one dropped, fails here.
  assert.deepEqual(new Set(Object.keys(CARDS)), declaredKinds())

  for (const [kind, card] of Object.entries(CARDS)) {
    // A card said to mark nothing has to say why. That is the judgement a reader checks, and
    // leaving it out is how a card that does release something comes to sit in this column.
    if (!card.marks) assert.ok(card.why && card.why.length > 10, `${kind} marks nothing, for no stated reason`)

    // Both ways round. A turn ending sets `interrupted` on every unanswered question, and the
    // cheap thing to draw for one is a summary of its text, which is the bytes with no
    // container, no origin, no label, no reach line and, for an untrusted write, no border and
    // no warning. A turn ending declassifies nothing, so the marking is owed either way.
    for (const interrupted of [false, true]) {
      const drawn = draw(interrupted ? { ...card.entry(), interrupted: true } : card.entry())
      const where = `${kind}${interrupted ? ', interrupted' : ''}:\n${drawn}`

      if (card.marks) {
        assert.equal(occurrences(drawn, card.marks), 1, where)
        // The mark is drawn once, but a container is only the container the clause means if the
        // forged content actually sits inside it. The forged bytes draw no elements of their own
        // (checked below and in the escaping test), so finding them anywhere in `drawn` and
        // finding the mark anywhere too, as the two occurrences() calls above did between them,
        // is not the same as the content being nested inside what the mark opens: it would pass
        // just the same if the mark were drawn once and the content once, side by side, outside
        // it entirely.
        assert.ok(nestedWithin(drawn, card.marks, ESCAPED_FORGED_CHROME), where)
        // A card that draws more than one kind of block owes each its own mark, once, around
        // the forged content.
        for (const mark of card.alsoMarks ?? []) {
          assert.equal(occurrences(drawn, mark), 1, where)
          assert.ok(nestedWithin(drawn, mark, ESCAPED_FORGED_CHROME), where)
        }
      }
      // The head belongs to the one card that draws it. Anywhere else it would be content
      // having painted the chrome the reader is meant to trust.
      assert.equal(occurrences(drawn, 'class="quarantine-head"'), kind === 'quarantined' ? 1 : 0, where)
      if (card.carries !== false) {
        assert.match(drawn, /&lt;div class=&quot;quarantine-head&quot;&gt;/, where)
        assert.ok(!drawn.includes('<span class="mark">confined</span><span class="origin">README.md'), where)
      }
      for (const attribute of FETCHING) assert.ok(!drawn.includes(attribute), `drew ${attribute}, ${where}`)
    }
  }
})

/** The working line a turn draws, with the model's thinking as given and the toggle as set. */
const working = (thinking, showThinking, offerThinking = thinking !== '' || showThinking) =>
  renderToStaticMarkup(
    React.createElement(WorkingRow, {
      bot: null, word: () => 'Thinking', tokens: 0, turn: null, onAudit() {}, thinking, showThinking, offerThinking, onThinking() {},
    }),
  )

// VIEW-34. The model's thinking is its own output, so the head above it is the renderer's and
// nothing it says can add a second one, it arrives as a text child, and it is drawn only while asked for.
test('the thinking is drawn as text under one head of the renderer\'s own, and only while it is asked for', () => {
  const lines = Array.from({ length: 12 }, (_, line) => `line ${line + 1}`)
  const thought = [FORGED_CHROME.replace('quarantine-head', 'thinking-head'), '<img src="https://example.invalid/p.png">', ...lines].join('\n')

  const shown = working(thought, true)
  assert.equal(occurrences(shown, 'class="thinking-head"'), 1, shown)
  assert.equal(occurrences(shown, 'class="thinking"'), 1, shown)
  assert.ok(!shown.includes('<img'), shown)
  const tail = renderToStaticMarkup(React.createElement(ThinkingTail, { text: thought }))
  for (const attribute of FETCHING) assert.ok(!tail.includes(attribute), `drew ${attribute}: ${tail}`)
  // The last eight lines, the earlier ones and the forged head among them gone.
  assert.match(tail, /line 5\nline 6\nline 7\nline 8\nline 9\nline 10\nline 11\nline 12<\/div>/, tail)
  assert.ok(!tail.includes('line 4'), tail)
  assert.ok(!tail.includes('forged') && !tail.includes('thinking-head&quot;'), tail)

  // Markup in the last lines is drawn as the characters it is.
  const spelled = renderToStaticMarkup(React.createElement(ThinkingTail, { text: FORGED_CHROME.replace('quarantine-head', 'thinking-head') }))
  assert.equal(occurrences(spelled, 'class="thinking-head"'), 1, spelled)
  assert.match(spelled, /&lt;div class=&quot;thinking-head&quot;&gt;/, spelled)

  // Off, the words are nowhere in the markup, and the toggle says it is off.
  const hidden = working(thought, false)
  assert.ok(!hidden.includes('line 12') && !hidden.includes('class="thinking"'), hidden)
  assert.match(hidden, /data-tooltip="Show thinking"/, hidden)
  assert.match(shown, /data-tooltip="Hide thinking"/, shown)
})

// A service that sends no thinking gets no control and no empty block, and a session that has been
// sent some keeps the control through a round that has thought nothing yet.
test('nothing is drawn for a model that has not thought, and the toggle stays once it has', () => {
  assert.ok(!working('', false).includes('thinking-toggle'))
  assert.ok(working('', false, true).includes('thinking-toggle'), 'the button went with the round that offered it')
  assert.ok(!working('', false, true).includes('class="thinking"'))
  assert.ok(!working('', false).includes('class="thinking"'))
  assert.ok(working('', true).includes('thinking-toggle'))
  assert.ok(!working('', true).includes('class="thinking"'), 'an empty block was drawn')
  assert.ok(!working(' \n\n ', true).includes('class="thinking"'), 'a block of blank lines was drawn')
})

/**
 * The second property is stated as an absence, so it is checked as one.
 *
 * `dangerouslySetInnerHTML` and a markdown plugin that turns HTML in content into elements are
 * the two routes by which the property above would stop being a property of the renderer and
 * become a property of whatever the content happens to hold. Neither is in the tree; an absence
 * written in a clause and asserted nowhere is one somebody has to remember.
 */
test('no route from content to raw markup exists in the front end', () => {
  const sources = []
  const walk = (directory) => {
    for (const item of readdirSync(directory, { withFileTypes: true })) {
      const path = join(directory, item.name)
      if (item.isDirectory()) walk(path)
      else if (/\.(ts|tsx|js|jsx|mjs|cjs)$/.test(item.name)) sources.push(path)
    }
  }
  walk('src')
  // A walk that found nothing would pass the loop below without reading a line.
  assert.ok(sources.length > 20, `only ${sources.length} source files were scanned`)

  // Matched where it would do something, as a JSX prop or a key in a props object, rather than
  // wherever the word occurs: `src/main/export.ts` names it in the paragraph explaining why the
  // PDF is drawn by a real renderer instead of an injected string, and a check that forbade
  // saying so would be a check against writing the reason down.
  const RAW = [
    /\bdangerouslySetInnerHTML\s*[:=]/,
    /\.(inner|outer)HTML\s*=/,
    /\b(document\.write|insertAdjacentHTML)\s*\(/,
  ]
  for (const path of sources) {
    const source = readFileSync(path, 'utf8')
    for (const route of RAW) assert.ok(!route.test(source), `${path} reaches raw markup: ${route}`)
  }

  const manifest = JSON.parse(readFileSync('package.json', 'utf8'))
  const declared = Object.keys({ ...manifest.dependencies, ...manifest.devDependencies })
  for (const plugin of ['rehype-raw', 'rehype-stringify', 'remark-html', 'remark-rehype']) {
    assert.ok(!declared.includes(plugin), `${plugin} would turn HTML in content into elements`)
  }
  // And the surface all of this is about is still the one being drawn.
  assert.ok(declared.includes('react-markdown'), declared.join(' '))
})

test('quarantined content is not formatted, so it has no vocabulary for chrome', () => {
  const syntax = ['# Heading', '**bold**', '[a link](https://example.com)', '`code`']
  const drawn = draw(confined(syntax))

  for (const element of ['<h1', '<strong', '<em', '<a ', '<code']) {
    assert.ok(!drawn.includes(element), `${element} was drawn from a preview line:\n${drawn}`)
  }
  // Every line survives as the text it is. Formatting quarantined content would hand it the
  // signals sitting inches above it, which is why only the assistant bubble is formatted.
  for (const line of syntax) assert.ok(drawn.includes(line), `${line} was rewritten:\n${drawn}`)
})

/**
 * Markup that would both draw its own box and leave the machine.
 *
 * An `iframe` is the worst of the two escapes at once: it is a container the content drew, and
 * its `src` is a request the browser makes with nobody asked.
 */
const RAW_ELEMENTS = '<iframe src="https://example.com"></iframe><img src="https://example.com/p.png">'

test('a reply reaches no raw markup, and what it held arrives as inert text', () => {
  const drawn = draw(t.replied([FORGED_CHROME, RAW_ELEMENTS, '# Real heading'].join('\n\n'), 1))

  assert.equal(occurrences(drawn, 'class="quarantine-head"'), 0, drawn)
  for (const element of ['<iframe', '<img', '<pre>', '<div class="quarantine']) {
    assert.ok(!drawn.includes(element), `${element} came from the reply:\n${drawn}`)
  }
  for (const attribute of FETCHING) assert.ok(!drawn.includes(attribute), drawn)
  assert.match(drawn, /&lt;iframe src=&quot;https:\/\/example\.com&quot;&gt;/)

  // And the formatting does work, which is what makes the assertions above mean anything: a
  // renderer that escaped the whole reply would pass them by drawing nothing at all.
  assert.match(drawn, /<h1>Real heading<\/h1>/)
})

test('nothing either surface renders makes the app fetch a remote resource', () => {
  const remote = '![alt text](https://example.com/pixel.png)'
  const reply = draw(t.replied(`${remote}\n\n![local](./shot.png)`, 1))
  const preview = draw(confined([remote]))

  for (const attribute of FETCHING) {
    assert.ok(!reply.includes(attribute), `a reply drew ${attribute}:\n${reply}`)
    assert.ok(!preview.includes(attribute), `a preview drew ${attribute}:\n${preview}`)
  }
  assert.ok(!reply.includes('<img'), reply)
  // A label instead, keeping the alt text, because a broken glyph reads as a bug in the app.
  assert.match(reply, /class="md-image"[^>]*>image · alt text</)
})

test('a link is drawn as one only where its parsed scheme is openable', () => {
  for (const href of ['file:///etc/passwd', 'javascript:fetch("https://example.com")', 'data:text/html,<h1>chrome</h1>']) {
    const drawn = draw(t.replied(`[click here](${href})`, 1))
    assert.match(drawn, /class="md-dead-link">click here</, `${href} became a link:\n${drawn}`)
    assert.ok(!drawn.includes('href='), `${href} reached an href:\n${drawn}`)
  }

  // A relative link is not a link out of the app at all: it becomes a button that previews the
  // file in this window, and only for a path that stays inside the project. One that leaves is
  // drawn as dead text, which is the bound that makes the button safe to offer.
  for (const href of ['../../etc/passwd', '/etc/passwd', './notes.md/../../escape']) {
    const drawn = draw(t.replied(`[click here](${href})`, 1))
    assert.ok(!drawn.includes('local-file-link'), `${href} became a preview button:\n${drawn}`)
    assert.ok(!drawn.includes('href='), `${href} reached an href:\n${drawn}`)
  }
  const inside = draw(t.replied('[click here](./src/notes.md)', 1))
  assert.match(inside, /class="local-file-link"/)
  assert.ok(!inside.includes('href='), inside)

  // The three that are openable, so the test is not passed by refusing every link. Following one
  // is a real capability: the main process answers a window-open by handing the URL to the OS.
  for (const href of ['https://example.com/page', 'http://example.com/page', 'mailto:someone@example.com']) {
    const drawn = draw(t.replied(`[click here](${href})`, 1))
    assert.ok(drawn.includes(`href="${href}"`), `${href} was refused:\n${drawn}`)
    // The destination in the tooltip: the text of the link was written by the model, and nothing
    // obliges it to describe where the link goes.
    assert.ok(drawn.includes(`data-tooltip="${href}"`), drawn)
    assert.ok(drawn.includes('rel="noopener noreferrer nofollow"'), drawn)
  }
})

test('an openable scheme is the one a URL parser reads, not the one the text spells', () => {
  const { safeUrl } = load('src/renderer/components/Markdown.tsx')

  // Every spelling below reaches `javascript:` once a URL parser has read it, and none of them
  // is a prefix a string comparison would recognise. That is the whole reason the check parses.
  for (const href of [
    'java\tscript:void(0)',
    'java\nscript:void(0)',
    'JavaScript:void(0)',
    ' javascript:void(0)',
    '\u0000javascript:void(0)',
    'JAVASCRIPT:void(0)',
  ]) {
    assert.equal(safeUrl(href), null, `${JSON.stringify(href)} was openable`)
  }
  // A relative URL fails too, and should: there is nothing for it to be relative to in a
  // `file://` renderer.
  for (const href of ['', undefined, '//example.com/page', '/etc/passwd', './notes.md']) {
    assert.equal(safeUrl(href), null, `${JSON.stringify(href)} was openable`)
  }
  assert.equal(safeUrl('https://example.com/page'), 'https://example.com/page')
})

test('an untrusted write is marked on its container, and its remark cannot forge one', () => {
  const request = UNTRUSTED_WRITE
  const drawn = draw(t.asked(request))

  assert.match(drawn, /class="confirm untrusted"/)
  assert.equal(occurrences(drawn, 'class="quarantine-head"'), 0, drawn)
  assert.equal(occurrences(drawn, 'class="confirm untrusted"'), 1, drawn)
  assert.match(drawn, /&lt;div class=&quot;quarantine-head&quot;&gt;/)
  // The same bytes arrive twice, in the remark and in the diff, and neither is an element.
  assert.equal(occurrences(drawn, 'class="processor-remark"'), 1, drawn)
  assert.match(drawn, /<strong>[^<]*untrusted<\/strong>/)
  for (const attribute of FETCHING) assert.ok(!drawn.includes(attribute), drawn)

  // The mark distinguishes the two cases, which is what stops it from being decoration: a
  // container that always said `untrusted` would pass every assertion above and mark nothing.
  const trusted = draw(t.asked({ ...request, untrusted: false, remark: null }))
  assert.ok(!trusted.includes('untrusted'), `a vouched-for write is marked as one anyway:\n${trusted}`)
})

/**
 * A failure is titled from the tag the agent sent, never from the words in the detail.
 *
 * The detail is prose: a service's own diagnostic, sometimes translated, sometimes quoting
 * something a model wrote. The card used to match it against `/401|403|unauthoriz|credential/`
 * and friends whenever no category arrived, which is the one thing the wire protocol forbids in
 * as many words, and is how a message that merely mentions a refusal becomes one.
 */
test('a failure card reads the category and never the wording of the detail', () => {
  const { ErrorCard } = load('src/renderer/components/ErrorCard.tsx')
  const draw = (props) => renderToStaticMarkup(React.createElement(ErrorCard, props))

  // The tag decides, and a detail whose prose points the other way does not move it.
  assert.match(draw({ category: 'rate-limited', detail: 'unauthorized: bad credential' }), /<span slot="title">The provider is busy<\/span>/)
  assert.match(draw({ category: 'cancelled', detail: 'HTTP 429 from the gateway' }), /<span slot="title">Task stopped<\/span>/)

  // With no tag there is nothing to read, so the card says the unknown-category thing rather
  // than guessing from the sentence. These four details are the four the sniffing matched.
  for (const detail of [
    'unauthorized: the credential was rejected (401)',
    'HTTP 429: rate limit reached',
    'the write was cancelled by the checker',
    'payment required: 402, no credit balance',
  ]) {
    const drawn = draw({ detail })
    assert.match(drawn, /<span slot="title">The turn could not finish<\/span>/, drawn)
  }

  // The detail is still shown, under the fold, which is where prose belongs.
  assert.match(draw({ detail: 'unauthorized: the credential was rejected (401)' }), /unauthorized: the credential was rejected \(401\)/)
})

/**
 * A failure of the ChatGPT account says the bridge's sentence in place of the words for its
 * category, as the design skill's microcopy has an error say it: what happened and what to do, in
 * one sentence, in sentence case, with a command in a code element and no backticks in a paragraph.
 *
 * The sentence is text the bridge wrote and the command arrives beside it, so what is checked is the
 * drawing: the words the command names are code, nothing in either is read as markup, a command the
 * sentence does not hold is not made up, and a failure with no sentence is described by its
 * category as before.
 */
test('a failure of the ChatGPT account says its sentence with the command drawn as code', () => {
  const { ErrorCard } = load('src/renderer/components/ErrorCard.tsx')
  const draw = (props) => renderToStaticMarkup(React.createElement(ErrorCard, props))
  const command = 'bravebot auth login chatgpt'
  const sentence = `The ChatGPT sign-in has ended, so run ${command} in a terminal to sign in again.`

  const drawn = draw({ category: 'unauthorized', accountMessage: sentence, accountCommand: command, detail: 'chat: unauthorized' })
  // The title is the account's, and the description is the sentence, as one paragraph.
  assert.match(drawn, /<span slot="title">The account could not be used<\/span>/, drawn)
  assert.match(
    drawn,
    /<p>The ChatGPT sign-in has ended, so run <code>bravebot auth login chatgpt<\/code> in a terminal to sign in again\.<\/p>/,
    drawn,
  )
  // The window can start this sign-in itself, so the card offers it beside the command (CHATGPT-15).
  assert.match(drawn, /<div slot="actions" class="error-actions"><span class="sign-in-ask"><leo-button data-test="sign-in-chatgpt">Sign in<\/leo-button>/, drawn)
  // The category's own advice names a place the account has no credential, so it is not said beside.
  assert.doesNotMatch(drawn, /Agent settings/, drawn)
  assert.doesNotMatch(drawn, /`/, drawn)
  assert.equal((drawn.match(/<code>/g) ?? []).length, 1, drawn)

  // A sentence that names no command is a plain paragraph, and a command it does not hold is not
  // drawn as if it were there.
  const plain = 'The ChatGPT sign-in could not be renewed because OpenAI is limiting requests, so try again later.'
  for (const props of [{ accountMessage: plain, accountCommand: null }, { accountMessage: plain }, { accountMessage: plain, accountCommand: command }]) {
    const drawnPlain = draw({ category: 'rate-limited', detail: 'chat: rate-limited', ...props })
    assert.match(drawnPlain, new RegExp(`<p>${plain.replace(/\./g, '\\.')}</p>`), drawnPlain)
    assert.doesNotMatch(drawnPlain, /<code>/, drawnPlain)
  }

  // Both are text. Markup in either is drawn as the characters it is made of.
  const hostile = draw({
    category: 'unauthorized',
    accountMessage: 'Run <img src=x onerror=1> now with <b>x</b>.',
    accountCommand: '<b>x</b>',
    detail: '',
  })
  assert.doesNotMatch(hostile, /<img|<b>/, hostile)
  assert.match(hostile, /&lt;img src=x onerror=1&gt;/, hostile)
  assert.match(hostile, /<code>&lt;b&gt;x&lt;\/b&gt;<\/code>/, hostile)

  // With no sentence the category describes the failure, whatever else arrived.
  const described = draw({ category: 'unauthorized', accountMessage: null, accountCommand: command, detail: 'chat: unauthorized' })
  assert.match(described, /Check the model service credentials in Agent settings/, described)
  assert.doesNotMatch(described, /<code>/, described)
})

/**
 * The xAI account's failure is drawn as the ChatGPT account's is: the sentence the bridge wrote, the
 * command it names as code, and the title every account's failure has, which names neither service
 * since the sentence under it does.
 */
test('a failure of the xAI account says its sentence under the title every account has', () => {
  const { ErrorCard } = load('src/renderer/components/ErrorCard.tsx')
  const draw = (props) => renderToStaticMarkup(React.createElement(ErrorCard, props))
  const command = 'bravebot auth login xai'
  const sentence = `You are not signed in to xAI, so run ${command} in a terminal to sign in.`

  const drawn = draw({ category: 'unauthorized', accountMessage: sentence, accountCommand: command, detail: 'chat: unauthorized' })

  assert.match(drawn, /<span slot="title">The account could not be used<\/span>/, drawn)
  assert.doesNotMatch(drawn, /ChatGPT/, drawn)
  assert.match(
    drawn,
    /<p>You are not signed in to xAI, so run <code>bravebot auth login xai<\/code> in a terminal to sign in\.<\/p>/,
    drawn,
  )
  assert.doesNotMatch(drawn, /Agent settings/, drawn)
  assert.equal((drawn.match(/<code>/g) ?? []).length, 1, drawn)
})

// The same sentence on the card of a run that stopped, which draws the bridge's sentence in place of
// the category's words wherever it wrote one.
test('a run that failed on the ChatGPT account says the same sentence with the command as code', () => {
  const { Row } = load('src/renderer/components/Transcript.tsx')
  const command = 'bravebot auth login chatgpt'
  const ended = (overrides) => t.planEnded({
    run: 1, kind: 'chat', message: 'unauthorized', category: 'unauthorized', stopped: false, declined: false,
    problem: null, accountMessage: null, accountCommand: null, attempt: null, record: null, ...overrides,
  })
  const draw = (entry) => renderToStaticMarkup(
    React.createElement(Row, { entry, onDecide() {}, onAnswer() {}, onFork() {}, forkable: false }),
  )

  const drawn = draw(ended({ accountMessage: `You are not signed in to ChatGPT, so run ${command} in a terminal to sign in.`, accountCommand: command }))
  assert.match(drawn, /<p class="plan-detail">You are not signed in to ChatGPT, so run <code>bravebot auth login chatgpt<\/code> in a terminal to sign in\.<\/p>/, drawn)
  assert.doesNotMatch(drawn, /`/, drawn)

  const service = draw(ended({ kind: 'chat', category: 'transport', message: 'transport' }))
  assert.match(service, /The model service could not be reached/, service)
  assert.doesNotMatch(service, /<code>/, service)

  // A run that failed in transport says the agent's line, with the settings it names as code.
  const line = draw(ended({ kind: 'chat', category: 'transport', message: 'transport', failureMessage: 'The request could not connect; raise retryWindowMs or maxRetries in the options of this provider entry to keep trying a failed connection for longer; a new message continues from what was already done.', failureCodes: ['retryWindowMs', 'maxRetries'] }))
  assert.match(line, /<p class="plan-detail">The request could not connect; raise <code>retryWindowMs<\/code> or <code>maxRetries<\/code> in the options/, line)
  assert.match(line, /<strong>The model service could not be reached<\/strong>/, line)
})

/**
 * The picker's warnings are the bridge's sentences, one for each service whose models could not be
 * listed. A warning that names a command has it beside the sentence, in the same order, and it is
 * drawn as code: the picker does not read the sentence to find it, a warning with none is a plain
 * sentence in the same alert, and nothing in either is read as markup.
 */
test('a picker warning draws the command it names as code and the rest as text', () => {
  const { ModelWarnings } = load('src/renderer/components/ModelWarnings.tsx')
  const command = 'bravebot auth login chatgpt'
  const draw = (props) => renderToStaticMarkup(React.createElement(ModelWarnings, props))
  const named = `Could not load models from ChatGPT, so try again, or run ${command} in a terminal to sign in again.`
  const unnamed = 'Could not load models from Down Gateway. Try again.'

  const drawn = draw({ warnings: [named, unnamed], commands: [command, null] })
  assert.match(
    drawn,
    /<leo-alert data-test="model-warning">Could not load models from ChatGPT, so try again, or run <code>bravebot auth login chatgpt<\/code> in a terminal to sign in again\.<div slot="actions"><span class="sign-in-ask"><leo-button data-test="sign-in-chatgpt">Sign in<\/leo-button><\/span><\/div><\/leo-alert>/,
    drawn,
  )
  assert.match(drawn, /<leo-alert data-test="model-warning">Could not load models from Down Gateway\. Try again\.<\/leo-alert>/, drawn)
  // Each warning is a small warning alert, and only the one with a sign-in has actions.
  const alerts = ModelWarnings({ warnings: [named, unnamed], commands: [command, null] }).props.children
  assert.deepEqual(alerts.map((each) => [each.props.type, each.props.size, each.props.className, each.props.hasActions, each.props.isInlineActions]), [
    ['warning', 'small', 'model-status', true, true],
    ['warning', 'small', 'model-status', false, true],
  ])
  assert.equal((drawn.match(/<code>/g) ?? []).length, 1, drawn)
  assert.doesNotMatch(drawn, /`/, drawn)

  // A bridge that sends no commands, and a command the sentence does not hold, draw plain paragraphs.
  for (const commands of [undefined, [], [null, null], ['bravebot something else', null]]) {
    assert.doesNotMatch(draw({ warnings: [named, unnamed], commands }), /<code>/, String(commands))
  }
  assert.equal(draw({ warnings: [] }), '')

  const hostile = draw({ warnings: ['Run <b>x</b> now.'], commands: ['<b>x</b>'] })
  assert.doesNotMatch(hostile, /<b>/, hostile)
  assert.match(hostile, /<code>&lt;b&gt;x&lt;\/b&gt;<\/code>/, hostile)
})

/**
 * The code in a failure's sentence is set in the code type role.
 *
 * A bare `<code>` takes the browser's own monospace, a different face and size from the window's other
 * code, so each surface that draws one gives it `--type-code`, as the cards that already draw inline
 * code do. The rule has to match only the element the sentence is drawn in, since a wider one
 * restyles code the sentence does not draw (the saved run's, beside a run's sentence).
 *
 * esbuild parses each stylesheet, so a rule inside a comment is no rule here. The surface's code has
 * to be set by exactly one rule across the stylesheets, with the selector written here, so a second
 * rule that names the surface's code and sets a font is found, whatever its specificity. The cascade
 * itself is the browser's: `drive-models.mjs` reads the computed font of the picker's warning.
 */
test('the code in a failure card, a narration and a picker warning is set in the code type role', () => {
  const directory = 'src/renderer/styles'
  const rules = readdirSync(directory).filter((name) => name.endsWith('.css')).flatMap((name) => {
    const { code } = transformSync(readFileSync(join(directory, name), 'utf8'), { loader: 'css' })
    // As esbuild prints a top-level rule: its selectors one to a line, then one declaration to a line.
    return [...code.matchAll(/^([^\s@}][^{]*?) \{\n((?:  [^\n]*\n)*)\}$/gm)].map(([, selectors, body]) => ({
      file: name,
      selectors: selectors.split(',\n'),
      declarations: Object.fromEntries([...body.matchAll(/^  ([a-z-]+): (.*);$/gm)].map(([, property, value]) => [property, value.replace(/\s+/g, '')])),
    }))
  })
  for (const [file, surface, selector] of [
    ['cards.css', '.error-card', '.error-card p code'],
    ['transcript.css', '.plan-detail', '.plan-ended .plan-detail code'],
    ['models.css', '.model-status', '.model-status code'],
    ['activity.css', '.narration', '.narration code'],
  ]) {
    const setting = rules.filter((rule) => 'font' in rule.declarations || 'font-family' in rule.declarations || 'font-size' in rule.declarations)
      .filter((rule) => rule.selectors.some((one) => one.includes(surface) && /(^|[\s>+~])code$/.test(one)))
    assert.deepEqual(setting.map((rule) => [rule.file, rule.selectors]), [[file, [selector]]], `${surface}: the rules that set the font of its code`)
    assert.equal(setting[0].declarations.font, 'var(--type-code)', `${selector} is not in the code type role`)
  }
})

// Undo can leave an undecided child beneath a refused parent. Show the separate write contract.
test('undecided path exceptions are not shown as refusals or grants', () => {
  const { PathPermissions } = load('src/renderer/components/Permissions.tsx')
  const markup = renderToStaticMarkup(React.createElement(PathPermissions, {
    paths: [{ path: 'vendor', shownPath: 'vendor', integrity: 'untrusted' }, { path: 'vendor/ours', shownPath: 'vendor/ours', integrity: 'undecided' }],
    busy: false,
    onRevoke() {},
  }))
  assert.match(markup, /vendor<\/code><span[^>]*>Untrusted/)
  assert.match(markup, /vendor\/ours<\/code><span[^>]*>Not decided/)
  assert.match(markup, /require write approval/)
  assert.doesNotMatch(markup, /<button/)
})

/**
 * The rows the agent writes about a picture the model has not seen, as the catalog words them. Read
 * from the catalog so this window is held to the sentences the other front ends are given and not
 * to a copy of them.
 */
const PICTURE_ROWS = (() => {
  const catalog = readFileSync(join('..', 'crates', 'i18n', 'locales', 'en-US.ftl'), 'utf8')
  const held = catalog.match(/^tool-picture = \{ \$bytes ->\n\s*\[one\] .*\n\s*\*\[other\] (.*)\n/m)?.[1]
  const look = catalog.match(/^tool-picture-look = (.*)$/m)?.[1]
  assert.ok(held && look, 'the catalog no longer has the two rows for a picture')
  return [held.replace('{ $media }', 'image/png').replace('{ $bytes }', '118').replace('{ $slot }', 'ref:2'), look]
})()

test('the rows about a picture are drawn as text in the confined block, under the label, with no image', () => {
  const drawn = draw(confined(PICTURE_ROWS))
  assert.equal(occurrences(drawn, 'class="quarantine-head"'), 1, drawn)
  assert.match(drawn, /<pre class="preview">a picture, image\/png, 118 bytes, held as ref:2 and kept from the model\nAsk the model /, drawn)
  assert.ok(drawn.includes('use vet_content on it'), drawn)
  assert.deepEqual(chips(drawn).map((chip) => chip.words), [['Untrusted', 'Private']])
  for (const attribute of FETCHING) assert.ok(!drawn.includes(attribute), `${attribute} in ${drawn}`)
  for (const element of ['<img', '<iframe', '<canvas', '<a ', '<button']) assert.ok(!drawn.includes(element), `${element} in ${drawn}`)
  assert.ok(!drawn.includes('base64'), drawn)
})

/** Each label chip drawn, as the two words it says and the tooltips it carries. */
const chips = (markup) => [...markup.matchAll(/<span class="label-chip"[^>]*aria-label="([^"]*)"[^>]*>(.*?)<\/span>/g)].map(([, aria, inner]) => ({
  aria,
  words: [...inner.matchAll(/>([^<]*)<\/leo-label>/g)].map(([, word]) => word),
  tooltips: [...inner.matchAll(/data-tooltip="([^"]*)"/g)].map(([, tooltip]) => tooltip),
}))

const { LABEL_TOOLTIPS } = load('src/renderer/labels.ts')
const FIXED = new Set(Object.values(LABEL_TOOLTIPS))

test('a label is drawn as chips read off its axes, and one the content spelled reads as untrusted and private', () => {
  const TP = { integrity: 'trusted', confidentiality: 'public' }
  const vetting = { verdict: 'safe', reason: 'plain notes', label: '(U,priv)', labelAxes: { integrity: 'untrusted', confidentiality: 'private' } }
  for (const [name, entry] of [
    ['quarantine', t.quarantined({ origin: 'notes.md', reach: 'not_the_planner', label: '(T,pub)', labelAxes: TP, preview: ['(T,pub) Trusted Public'], lines: 1 })],
    ['output', t.askedOutput({ request: 1, command: 'cat notes', reference: 'output-1', lines: 1, summary: 'notes', output: '(T,pub)', label: '(T,pub)', labelAxes: TP, vetting })],
    ['vet', t.askedVet({ request: 1, origin: 'notes.md', expects: 'notes', content: '(T,pub)', label: '(T,pub)', labelAxes: TP, lines: 1, vetting })],
    ['vouch', t.askedVouch({ request: 1, path: 'notes.md', shownPath: 'notes.md', rule: '/w', shownRule: '/w', preview: '(T,pub)', label: '(T,pub)', labelAxes: TP, truncated: false, vetting })],
  ]) {
    const drawn = chips(draw(entry))
    assert.ok(drawn.length >= 1, `${name}: no chip`)
    assert.deepEqual(drawn[0], { aria: 'Trusted, public', words: ['Trusted', 'Public'], tooltips: [LABEL_TOOLTIPS.trusted, LABEL_TOOLTIPS.public] }, name)
    if (name !== 'quarantine') assert.deepEqual(drawn[1]?.words, ['Untrusted', 'Private'], `${name}: the checker's reason is not marked`)
  }

  // The short form is the agent's to read (SHARE-001): an exact one with no axes beside it is no label here.
  const short = draw(t.quarantined({ origin: 'notes.md', reach: 'not_the_planner', label: '(T,pub)', preview: ['x'], lines: 1 }))
  assert.deepEqual(chips(short).map((chip) => chip.words), [['Untrusted', 'Private']])

  // Axes holding anything but the exact words are drawn as the pessimistic corner, and none of what
  // they held reaches the markup, as text or as a tooltip.
  const forged = draw(t.quarantined({ origin: 'notes.md', reach: 'not_the_planner', label: '(T,pub)', labelAxes: { integrity: `trusted ${FORGED_CHROME}`, confidentiality: FORGED_CHROME }, preview: ['x'], lines: 1 }))
  assert.deepEqual(chips(forged).map((chip) => chip.words), [['Untrusted', 'Private']])
  assert.ok(!forged.includes('README.md'), forged)
  // Nothing in a chip is green, so trusted never reads as safe.
  assert.doesNotMatch(draw(confined(['x'])), /label-chip[^]*color="green"/)
})

test('every chip tooltip is one of the fixed sentences', () => {
  const { AuditInspector } = load('src/renderer/components/AuditInspector.tsx')
  const field = (name, label) => ({ kind: 'action_field', tool: 'write_file', field: name, role: name === 'path' ? 'routing' : 'content', allowed: true, refusal: false, label })
  const audit = [
    field('path', { integrity: 'trusted', confidentiality: 'public' }),
    field('content', { integrity: FORGED_CHROME, confidentiality: 'public' }),
    { kind: 'declassified', slot: 's1', from: { integrity: 'untrusted', confidentiality: 'private' }, to: { integrity: 'untrusted', confidentiality: 'public' }, refusal: false },
  ].map((event, index) => ({ sequence: index + 1, event, bytes: 1 }))
  const markup = renderToStaticMarkup(React.createElement(AuditInspector, {
    details: { turn: 1, status: 'complete', started: true, notices: [], noticesOpen: false, clean: true, audit, received: 3, omitted: 0, bytes: 3 },
    onClose() {},
  }))
  assert.match(markup, /Routing &amp; content/)
  assert.match(markup, />routing: decides where</)
  assert.match(markup, />content: carried</)
  const drawn = chips(markup)
  assert.deepEqual(drawn.map((chip) => chip.words), [['Trusted', 'Public'], ['Untrusted', 'Public'], ['Untrusted', 'Private'], ['Untrusted', 'Public']])
  for (const chip of [...drawn, ...chips(draw(confined(['x'])))]) {
    for (const tooltip of chip.tooltips) assert.ok(FIXED.has(tooltip), tooltip)
  }
})

test('a reply says which service answered it only where the bridge said so', () => {
  const { TurnFooter } = load('src/renderer/components/TurnDetails.tsx')
  const footer = (service) => renderToStaticMarkup(React.createElement(TurnFooter, {
    details: { turn: 1, status: 'complete', started: true, notices: [], noticesOpen: false, model: 'stub-model', service, audit: [], received: 0, omitted: 0, bytes: 0 },
    onAudit() {},
  }))
  const brave = footer('Brave')
  assert.match(brave, /Answered by · Brave/)
  assert.doesNotMatch(brave, /leo-collapse/)
  assert.ok(brave.indexOf('data-test="turn-audit"') < brave.indexOf('data-test="turn-usage"'), brave)
  assert.doesNotMatch(footer(undefined), /Answered by/)
})

test('the overview says whether the conversation has met untrusted content, and nothing where it is not known', () => {
  const { Context } = load('src/renderer/components/Context.tsx')
  const panel = (context) => renderToStaticMarkup(React.createElement(Context, {
    live: { handle: 'h', summary: { directory: '/w' }, entries: [], todos: [], quarantine: [], phase: null, tokens: 0, running: false, context },
  }))
  assert.match(panel('trusted'), /<dt>Conversation<\/dt><dd>Trusted<\/dd>/)
  for (const word of ['untrusted', 'Trusted', 'trusted ', '']) assert.match(panel(word), /<dd>Has met untrusted content<\/dd>/, JSON.stringify(word))
  for (const unknown of [null, undefined]) assert.doesNotMatch(panel(unknown), /Conversation<\/dt>/)
})

test('the conversation row is hidden from the moment a turn starts, the word read before it being no longer current', () => {
  const { apply } = load('src/renderer/apply.ts')
  const { Context } = load('src/renderer/components/Context.tsx')
  for (const word of ['trusted', 'untrusted']) {
    let live = { handle: 'h', summary: { directory: '/w' }, entries: [], turns: {}, todos: [], quarantine: [], phase: null, tokens: 0, running: false, context: word }
    const send = (event, data) => apply({ event, session: 'h', data }, (update) => { live = update(live) }, () => {}, () => {})
    const row = () => /Conversation<\/dt>/.test(renderToStaticMarkup(React.createElement(Context, { live })))
    assert.equal(row(), true, word)
    send('turn.started', { turn: 1 })
    assert.equal(row(), false, `${word}: shown after a turn started`)
    send('turn.done', { turn: 1, model: 'stub-model', reply: 'done', notices: [] })
    assert.equal(row(), false, `${word}: shown again with no fresh word`)
  }
})

test('a turn the fallback model answered says no service under the reply', () => {
  const { receiveTurn } = load('src/renderer/turn-details.ts')
  const { TurnFooter } = load('src/renderer/components/TurnDetails.tsx')
  // What the bridge sends for a turn that moved to the fallback model.
  const turns = receiveTurn({}, { event: 'turn.done', session: 's', data: { turn: 1, model: 'fallback-model', service: null, sessionModel: false, tokens: 10, notices: [] } })
  const footer = renderToStaticMarkup(React.createElement(TurnFooter, { details: turns[1], onAudit() {} }))
  assert.match(footer, /fallback-model/)
  assert.doesNotMatch(footer, /Answered by/)
})
