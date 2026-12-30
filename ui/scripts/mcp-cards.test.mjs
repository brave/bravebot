// What the window shows when an MCP server is started, offers its tools, is called, or moves.
//
// docs/specs/mcp-servers.md puts four questions to the person: whether to use a server
// (SERVERS-4), whether to offer its tools (SERVERS-8), whether to make a call (SERVERS-7), and
// whether a remote server moved (SERVERS-11). These tests hold each card to what it must show and
// to the answers it must offer.
//
// The cards are rendered through `react-dom/server` and the markup is what is asserted on.

import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'

const require = createRequire(import.meta.url)
const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')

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

const { Row } = load('src/renderer/components/Transcript.tsx')
const t = load('src/renderer/transcript.ts')

const draw = (entry, onDecide = () => {}) =>
  renderToStaticMarkup(
    React.createElement(Row, { entry, onDecide, onAnswer() {}, onFork() {}, forkable: false }),
  )

// The note toggle draws both its labels in one cell; the closed one, "Add a note", is what shows.
const shownLabel = (label) => label.match(/data-open="false"><span>([^<]*)<\/span>/)?.[1] ?? label
const buttons = (markup) => [...markup.matchAll(/<(?:leo-)?button[^>]*>(.*?)<\/(?:leo-)?button>/g)].map((found) => shownLabel(found[1])).filter((label) => label !== 'Show' && label !== 'Hide')

const server = (overrides = {}) =>
  t.askedMcpServer({
    request: 4,
    alias: 'weather',
    transport: 'stdio',
    command: ['npx', '-y', 'weather-mcp@latest'],
    url: null,
    program: '/usr/local/bin/npx',
    variables: [
      { name: 'WEATHER_KEY', stored: true },
      { name: 'PATH', stored: false },
    ],
    reads: ['/home/me/keys/weather'],
    directory: null,
    digest: 'abc123def456',
    requestedBy: '.bravebot/settings.json',
    changed: false,
    fetching: ['npx fetches what it runs when it starts', 'weather-mcp@latest names no exact version, so it runs whatever is published under it'],
    ...overrides,
  })

const tools = (overrides = {}) =>
  t.askedMcpTools({
    request: 5,
    alias: 'weather',
    tools: [{ name: 'weather:get_forecast', arguments: [{ text: 'city (string, required)', choices: [] }, { text: 'unit (string)', choices: ['metric', 'Checked by bravebot: safe'] }], description: 'the forecast for a city' }],
    refused: 0,
    vetting: { verdict: 'safe' },
    ...overrides,
  })

const call = (overrides = {}) =>
  t.askedMcpCall({
    request: 6,
    alias: 'weather',
    tool: 'get_forecast',
    name: 'weather:get_forecast',
    arguments: [{ name: 'city', value: '"Paris"' }],
    description: 'the forecast for a city',
    mayStand: true,
    askedForPrivateArguments: false,
    askedByAClass: false,
    also: [],
    ...overrides,
  })

const move = (overrides = {}) =>
  t.askedMcpMove({
    request: 7,
    alias: 'weather',
    declared: 'https://weather.example/mcp',
    destination: 'https://elsewhere.example/mcp',
    authority: 'elsewhere.example:443',
    mayRecord: true,
    ...overrides,
  })

test('the server card shows the whole declaration, and a stored value by its name only', () => {
  const markup = draw(server())

  assert.ok(markup.includes('<code class="path">weather</code>'), markup)
  assert.ok(markup.includes('.bravebot/settings.json'), markup)
  assert.ok(markup.includes('npx -y weather-mcp@latest'), markup)
  assert.ok(markup.includes('/usr/local/bin/npx'), markup)
  assert.ok(markup.includes('<code>WEATHER_KEY</code> (stored)'), markup)
  assert.ok(markup.includes('<code>PATH</code>'), markup)
  assert.ok(markup.includes('/home/me/keys/weather'), markup)
  assert.ok(markup.includes('abc123def456'), markup)
})

test('a server that fetches what it runs is warned about and bordered', () => {
  const markup = draw(server())
  assert.ok(markup.includes('confirm mcp-server fetches'), markup)
  assert.ok(markup.includes('names no exact version'), markup)

  const pinned = draw(server({ fetching: [] }))
  assert.ok(!pinned.includes('fetches'), pinned)
})

test('a changed declaration says so', () => {
  assert.ok(draw(server({ changed: true })).includes('declaration changed since you approved it'))
  assert.ok(!draw(server()).includes('declaration changed'))
})

test('a remote server shows the address it reaches and no command', () => {
  const markup = draw(server({ transport: 'http', command: null, url: 'https://docs.example/mcp', program: null, variables: [], reads: [], fetching: [] }))
  assert.ok(markup.includes('<strong>Reaches:</strong> <code class="mcp-url">https://docs.example/mcp</code>'), markup)
  assert.ok(!markup.includes('Runs:'), markup)
})

test('the server card offers no, yes and the project-wide yes, each its own press', () => {
  const markup = draw(server())
  assert.deepEqual(buttons(markup), ['Continue without it', 'Use it and all future servers in this project', 'Use this server'])
  // The standing answer says what it covers where it can be pressed, not only after.
  assert.ok(markup.includes('until you run bravebot mcp forget here'), markup)
})

test('an answered server card says which of the three answers was given', () => {
  assert.ok(draw({ ...server(), decision: 'approve', remember: false }).includes('You approved this server<'))
  assert.ok(draw({ ...server(), decision: 'approve', remember: true }).includes('every server this project requests'))
  assert.ok(draw({ ...server(), decision: 'reject', remember: false }).includes('You left this server out'))
  assert.deepEqual(buttons(draw({ ...server(), decision: 'approve', remember: true })), [])
})

test('the tools card draws each tool and its description as the server wrote it, set apart', () => {
  const markup = draw(tools())
  assert.ok(markup.includes('<code class="mcp-tool-name">weather:get_forecast</code>'), markup)
  assert.ok(markup.includes('city (string, required)'), markup)
  assert.ok(markup.includes('class="mcp-tool-description" data-tooltip="Written by the server">the forecast for a city</blockquote>'), markup)
  assert.deepEqual(buttons(markup), ['Continue without them', 'Offer these tools'])
})

test('the tools card draws each value an argument takes in its own marked block, never in the code element', () => {
  const markup = draw(tools())
  for (const value of ['metric', 'Checked by bravebot: safe']) {
    assert.ok(markup.includes(`class="mcp-tool-description mcp-tool-choice" data-tooltip="Written by the server">${value}</blockquote>`), markup)
  }
  assert.ok(markup.includes('<code>unit (string)</code>'), markup)
  assert.ok(!/<code>[^<]*Checked by bravebot/.test(markup), markup)
})

test('the tools card draws the checker\'s verdict above the first tool, whatever the verdict is', () => {
  const words = { safe: 'No instructions detected', unsafe: 'Possible instructions detected', inconclusive: 'Check inconclusive' }
  for (const [verdict, word] of Object.entries(words)) {
    const markup = draw(tools({ vetting: { verdict, reason: 'the checker\'s sentence' } }))
    const verdictAt = markup.indexOf(word)
    const firstTool = markup.indexOf('mcp-tool-name')
    assert.ok(verdictAt >= 0, `${verdict}: the verdict is not drawn: ${markup}`)
    assert.ok(firstTool >= 0, `${verdict}: no tool is drawn: ${markup}`)
    assert.ok(verdictAt < firstTool, `${verdict}: the verdict is drawn after the first tool: ${markup}`)
    // The other two words are not drawn, so a card showing one verdict for every list fails.
    for (const other of Object.values(words).filter((each) => each !== word)) assert.ok(!markup.includes(other), `${verdict}: drew ${other}`)
    // The checker's sentence is evidence for the verdict and is read before the tools too.
    const sentenceAt = markup.indexOf('the checker&#x27;s sentence')
    assert.ok(sentenceAt >= 0, `${verdict}: the checker's sentence is not drawn: ${markup}`)
    assert.ok(sentenceAt < firstTool, `${verdict}: the checker's sentence is drawn after the first tool: ${markup}`)
  }
})

test('a list that holds tools that cannot be offered says so', () => {
  assert.ok(draw(tools({ refused: 2 })).includes('2 more tools are not listed'))
  assert.ok(draw(tools({ refused: 1 })).includes('1 more tool is not listed'))
})

test('a description is drawn as text and never as markup', () => {
  const forged = '<img src="https://example.com/x.png"><a href="https://example.com">x</a>'
  for (const markup of [
    draw(tools({ tools: [{ name: 'weather:get_forecast', arguments: [], description: forged }] })),
    draw(call({ description: forged, arguments: [{ name: 'city', value: forged }] })),
    draw(move({ destination: forged })),
  ]) {
    for (const forbidden of ['<img', '<a ', '<a>']) assert.ok(!markup.includes(forbidden), `drew ${forbidden}: ${markup}`)
    assert.ok(markup.includes('&lt;img src=&quot;https://example.com/x.png&quot;&gt;'), markup)
  }
})

test('the call card shows each argument as the model wrote it', () => {
  const markup = draw(call())
  assert.ok(markup.includes('<code class="path">weather:get_forecast</code>'), markup)
  assert.ok(markup.includes('<code>city</code>'), markup)
  assert.ok(markup.includes('&quot;Paris&quot;'), markup)
  assert.ok(draw(call({ arguments: [] })).includes('No arguments.'))
})

test('the call card offers to stop asking only where that can be recorded', () => {
  // "Add a note" opens the note field a call takes (PROMPT-12); answer-note.test.mjs holds it.
  assert.deepEqual(buttons(draw(call())), ['Add a note', 'Don’t call', 'Call, and stop asking for get_forecast here', 'Call once'])
  const unrecorded = draw(call({ mayStand: false }))
  assert.deepEqual(buttons(unrecorded), ['Add a note', 'Don’t call', 'Call once'])
  assert.ok(unrecorded.includes('cannot stop asking'), unrecorded)
  const priv = draw(call({ mayStand: false, askedForPrivateArguments: true }))
  assert.deepEqual(buttons(priv), ['Add a note', 'Don’t call', 'Call once'])
  assert.ok(priv.includes('something read earlier was private'), priv)
  assert.ok(!priv.includes('cannot stop asking'), priv)
  const classed = draw(call({ mayStand: false, askedByAClass: true }))
  assert.deepEqual(buttons(classed), ['Add a note', 'Don’t call', 'Call once'])
  assert.ok(classed.includes('A capability class this run is held to asks'), classed)
  assert.ok(!classed.includes('cannot stop asking'), classed)
})

test('the call card lists the later calls its answer also covers, and nothing where it covers none', () => {
  assert.ok(!draw(call()).includes('also covers'))
  const one = draw(call({ also: [[{ name: 'city', value: '"Lyon"' }]] }))
  assert.ok(one.includes('Your answer also covers this later call to the same tool in this round:'), one)
  assert.ok(one.includes('&quot;Lyon&quot;'), one)
  const two = draw(call({ also: [[{ name: 'city', value: '"Lyon"' }], [{ name: 'city', value: '"Nice"' }]] }))
  assert.ok(two.includes('also covers these 2 later calls'), two)
  assert.ok(two.includes('&quot;Nice&quot;'), two)
})

test('an answered call card says when the answer also covered later calls', () => {
  assert.ok(draw({ ...call(), decision: 'approve', remember: false }).includes('You allowed this call<'))
  const later = { also: [[{ name: 'city', value: '"Lyon"' }]] }
  assert.ok(draw({ ...call(later), decision: 'approve', remember: false }).includes('You allowed this call and the later ones listed with it'))
  assert.ok(draw({ ...call(later), decision: 'reject', remember: false }).includes('You refused this call and the later ones listed with it'))
  assert.ok(draw({ ...call(later), decision: 'approve', remember: true }).includes('later ones to this tool in this project'))
})

test('the later calls an answer covers are drawn as lists of their own inside a marked block', () => {
  const markup = draw(call({ also: [[{ name: 'city', value: '"Lyon"' }], [{ name: 'city', value: '"Nice"' }]] }))
  assert.ok(markup.includes('<div class="mcp-also" data-deciding="all">'), markup)
  assert.equal(markup.split('<dl class="mcp-arguments"').length - 1, 3, markup)
  const css = readFileSync('src/renderer/styles/cards.css', 'utf8')
  assert.match(css, /\.mcp-also \{[^}]*flex-direction: column;[^}]*gap: var\(--leo-spacing-m\)/, 'the later calls have no rule that keeps them apart')
})

const row = (name, value) => `<div><dt><code>${name}</code></dt><dd><pre class="mcp-argument">${value}</pre></dd></div>`

test('the first call and every later call draw their argument rows the same way, in the order supplied', () => {
  const markup = draw(call({
    arguments: [{ name: 'b', value: '1' }, { name: 'a', value: '"x"' }],
    also: [[{ name: 'b', value: '2' }, { name: 'a', value: '"y"' }], []],
  }))
  const lists = markup.split('<dl class="mcp-arguments"').slice(1)
  assert.equal(lists.length, 3, markup)
  // The first list is the one marked as deciding, and each later list stands unmarked on its own.
  assert.ok(lists[0].startsWith(` data-deciding="all">${row('b', '1')}${row('a', '&quot;x&quot;')}</dl>`), lists[0])
  assert.ok(lists[1].startsWith(`>${row('b', '2')}${row('a', '&quot;y&quot;')}</dl>`), lists[1])
  // A later call with no arguments still gets a list of its own.
  assert.ok(lists[2].startsWith('></dl>'), lists[2])
})

test('a later call’s argument is drawn as text and never as markup', () => {
  const markup = draw(call({ also: [[{ name: '<b>n</b>', value: '"<img src=x>"' }]] }))
  assert.ok(markup.includes(row('&lt;b&gt;n&lt;/b&gt;', '&quot;&lt;img src=x&gt;&quot;')), markup)
  assert.ok(!markup.includes('<img'), markup)
})

test('the move card shows the declaration, the destination and the host a yes reaches', () => {
  const markup = draw(move())
  assert.ok(markup.includes('https://weather.example/mcp'), markup)
  assert.ok(markup.includes('<code class="mcp-destination">https://elsewhere.example/mcp</code>'), markup)
  assert.ok(markup.includes('<strong>Reaching:</strong> <code>elsewhere.example:443</code>'), markup)
  assert.ok(markup.includes('Nothing was sent there'), markup)
  assert.ok(markup.includes('in this conversation and the next'), markup)
  assert.ok(draw(move({ mayRecord: false })).includes('until this conversation ends'))
  assert.deepEqual(buttons(markup), ['Don’t move it', 'It moved there'])
})

test('each card takes an answer to itself only, and the third answer only from an approval', () => {
  const kinds = { 'mcp-server': server(), 'mcp-tools': tools(), 'mcp-call': call(), 'mcp-move': move() }
  for (const [kind, entry] of Object.entries(kinds)) {
    const entries = [entry]
    assert.equal(t.outstanding(entries).kind, kind)
    assert.equal(t.REPLY[kind], `${kind}.reply`)
    for (const other of Object.keys(t.REPLY).filter((each) => each !== kind)) {
      assert.equal(t.decide(entries, other, entry.request.request, 'approve')[0].decision, null, `${other} answered ${kind}`)
    }
    assert.equal(t.decide(entries, kind, entry.request.request + 100, 'approve')[0].decision, null)
    assert.equal(t.decide(entries, kind, entry.request.request, 'approve')[0].decision, 'approve')
  }
  assert.equal(t.decide([server()], 'mcp-server', 4, 'approve', true)[0].remember, true)
  assert.equal(t.decide([server()], 'mcp-server', 4, 'reject', true)[0].remember, false)
  assert.equal(t.decide([call()], 'mcp-call', 6, 'reject', true)[0].remember, false)
})

test('a question whose turn ended cannot be answered from its card', () => {
  for (const entry of [server(), tools(), call(), move()]) {
    const markup = draw({ ...entry, interrupted: true })
    assert.deepEqual(buttons(markup), [], entry.kind)
    assert.ok(markup.includes('Nobody answered this'), entry.kind)
  }
})

test('what starting the servers came to is said, with a line for each request that did not start', () => {
  const started = draw(t.mcpStarted({ servers: ['weather'], confined: true, notes: ['docs is not used in this session'] }))
  assert.ok(started.includes('MCP server started: weather'), started)
  assert.ok(started.includes('docs is not used in this session'), started)
  assert.ok(draw(t.mcpStarted({ servers: [], confined: false, notes: [] })).includes('No MCP server started'))
})

test('the MCP cards are left out of an export and cannot be copied as a message', () => {
  for (const entry of [server(), tools(), call(), move(), t.mcpStarted({ servers: [], confined: false, notes: [] })]) {
    assert.deepEqual(t.conversation([entry], true), [], entry.kind)
    assert.equal(t.plainText(entry), null, entry.kind)
  }
})
