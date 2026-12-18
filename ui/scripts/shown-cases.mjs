// One question of every kind the window puts to a person, each too tall for a small window, for
// PROMPT-4's tests. Each holds tokens, words no other part of its card draws, in the rows an
// approval rests on: the first and last of a list the answer waits on all of, and the first row
// of one it waits on the first row of. `standing` tokens are in rows only a standing answer waits
// on. A kind whose answer waits on nothing says why in `none`.
//
// shown.test.mjs checks that every token is drawn in a row the card marks as deciding, and
// drive-shown.mjs checks in the window that no approval is taken before every token was on screen.

const range = (count) => [...Array(count).keys()]
const pad = (n) => String(n).padStart(2, '0')
// How the agent writes out a character that draws as nothing, in the content of an output or vetting
// request and in the preview of a vouch request: a tag character with the letter it stands for, and
// a zero-width space. The card draws the request's text as it comes, so these are in the rows the
// person is deciding about.
const TAG_A = '\u2039U+E0041 A\u203A'
const ZERO_WIDTH = '\u2039U+200B\u203A'
// The sentence the agent words from its catalog for a count of two and of one, which the card draws
// as it comes and holds no copy of.
const TWO_HIDDEN = '2 characters in this text draw as nothing. Each is written out below as \u2039U+XXXX\u203A, and a tag character also as the letter it stands for. The model reads them as they are.'
const ONE_HIDDEN = '1 character in this text draws as nothing. It is written out below as \u2039U+XXXX\u203A, and a tag character also as the letter it stands for. The model reads it as it is.'
const filler = (words) => range(words).map((n) => ['the', 'checker', 'read', 'this', 'and', 'found', 'nothing', 'that', 'gives', 'orders'][n % 10]).join(' ')

// The question asked before the agent works in a directory (PROMPT-4, TRUST-23). It is a dialog
// opened by choosing a folder, not a card put to the transcript by a `*.request` event, so it is
// kept apart from CASES, whose loops put each case to the window as an event. The directory runs
// to three long components, so it scrolls inside its own box, and the tokens are the words no
// other row draws: both ends of the directory, the sentence the bridge words for a grant, and the
// file a yes is kept in.
const TRUST_DIRECTORY = `/work/zqy01/${'a'.repeat(255)}/${'b'.repeat(255)}/zqy02`
export const TRUST_CASE = {
  kind: 'trust',
  props: {
    directory: TRUST_DIRECTORY,
    keeping: '/home/zqy04/.bravebot/trusted',
    confinedLines: 'zqy03 A yes also lets a command run without asking when the sandbox confines it.',
  },
  tokens: ['zqy01', 'zqy02', 'zqy03', 'Trust it', 'Decline', 'A yes is kept', 'zqy04'],
  standing: [],
}

export const CASES = {
  confirm: {
    kind: 'confirm',
    event: 'confirm.request',
    request: {
      request: 101, path: 'docs/zqc04-notes.txt', shownPath: 'docs/zqc04-notes.txt', intent: 'edit', untrusted: false, existing: true, added: 81, removed: 0, exact: true,
      lineEndings: 'zqc05 the file keeps its CRLF line endings',
      remark: { preview: ['zqc06 changed blue to green'], lines: 1, label: '(U,priv)', labelAxes: { integrity: 'untrusted', confidentiality: 'private' } },
      credentials: range(24).map((n) => `api key at line ${n + 1}: sk-…${pad(n)}${n === 0 ? ' zqc01' : n === 23 ? ' zqc02' : ''}`),
      changes: [{ kind: 'added', text: 'zqc03 is the first line of the change' }, ...range(80).map((n) => ({ kind: 'added', text: `line ${n + 2} of the change` }))],
    },
    tokens: ['zqc01', 'zqc02', 'zqc03', 'zqc04', 'zqc05', 'zqc06'],
    standing: [],
  },
  run: {
    kind: 'run',
    event: 'run.request',
    request: {
      request: 102,
      stages: range(30).map((n) => ({ program: 'grep', resolved: '/usr/bin/grep', shownBinary: '/usr/bin/grep', args: [`zqr${pad(n + 1)}`], display: `grep zqr${pad(n + 1)}` })),
      directory: '/work/zqr36', shownDirectory: '/work/zqr36', releasesPrivate: false, canBeRemembered: true,
      line: 'grep zqr31 notes.md', writes: ['/work/project/zqr32.txt'], shownWrites: ['/work/project/zqr32.txt'], stdin: 'zqr33',
      ambient: [{ authority: 'agent-socket', named: 'zqr34' }], requestedScopes: ['zqr35'],
      confinement: { heading: 'confined to:', directories: ['/work/zqr37'], shownDirectories: ['/work/zqr37'], sentences: ['zqr38 each stage brings nothing more'] },
      vouches: [{ program: 'grep', args: ['zqr99'], display: 'grep zqr99' }], summary: 'search the notes',
    },
    tokens: ['zqr01', 'zqr30', 'zqr31', 'zqr32', 'zqr33', 'zqr34', 'zqr35', 'zqr36', 'zqr37', 'zqr38'],
    standing: ['zqr99'],
  },
  // A line the planner asked to run with no sandbox (SANDBOX-29): the warning and the sentence that
  // nothing is remembered are rows the approval waits on, and no standing answer is offered.
  unconfinedRun: {
    kind: 'run',
    event: 'run.request',
    request: {
      request: 117,
      stages: range(30).map((n) => ({ program: 'make', resolved: '/usr/bin/make', shownBinary: '/usr/bin/make', args: [`zqn${pad(n + 1)}`], display: `make zqn${pad(n + 1)}` })),
      directory: '/work/zqn31', shownDirectory: '/work/zqn31', releasesPrivate: false, canBeRemembered: false, ambient: [],
      confinement: null, notSandboxed: 'zqn32 this is not sandboxed', unconfined: true,
      unconfinedNote: 'zqn33 the planner asked for this one line to run with no sandbox',
      notRememberedNote: 'zqn34 neither the line nor the request is remembered',
      vouches: [], summary: 'build with no sandbox',
    },
    tokens: ['zqn01', 'zqn30', 'zqn31', 'zqn32', 'zqn33', 'zqn34'],
    standing: [],
  },
  output: {
    kind: 'output',
    event: 'output.request',
    request: {
      request: 103, command: 'cat zqo03.md', reference: 'output-1', lines: 120, summary: 'the notes', hidden: 2, hiddenNote: TWO_HIDDEN,
      output: [`zqo02 is the first line of the output ${TAG_A}${ZERO_WIDTH}`, ...range(119).map((n) => `line ${n + 2} of the output`)].join('\n'),
      vetting: { verdict: 'safe', reason: `zqo01 ${filler(80)}` },
    },
    tokens: ['zqo01', 'zqo02', 'zqo03', TAG_A, ZERO_WIDTH],
    standing: [],
  },
  vet: {
    kind: 'vet',
    event: 'vet.request',
    request: {
      request: 104, origin: 'zqv03.md', expects: 'zqv04 release notes', lines: 120, hidden: 1, hiddenNote: ONE_HIDDEN,
      content: [`zqv02 is the first line of the content ${TAG_A}`, ...range(119).map((n) => `line ${n + 2} of the content`)].join('\n'),
      vetting: { verdict: 'safe', reason: `zqv01 ${filler(80)}` },
    },
    tokens: ['zqv01', 'zqv02', 'zqv03', 'zqv04', TAG_A],
    standing: [],
  },
  'vet-picture': {
    kind: 'vet',
    event: 'vet.request',
    request: {
      request: 105, origin: 'zqp03.png', expects: 'zqp04 a screenshot', content: '', lines: 0,
      picture: { path: `/tmp/bravebot-copies/${'copy-'.repeat(60)}zqp02.png`, media: 'image/png', bytes: 2048 },
      vetting: { verdict: 'safe', reason: `zqp01 ${filler(160)}` },
    },
    tokens: ['zqp01', 'zqp02', 'zqp03', 'zqp04'],
    standing: [],
  },
  vouch: {
    kind: 'vouch',
    event: 'vouch.request',
    request: {
      request: 106, path: `vendor/${'deep/'.repeat(40)}zqu01.md`, truncated: true,
      shownPath: `vendor/${'deep/'.repeat(40)}zqu01.md`, rule: '/work/vendor', shownRule: '/work/vendor', hidden: 1, hiddenNote: ONE_HIDDEN,
      preview: [`zqu03 is the first line of the file ${TAG_A}`, ...range(119).map((n) => `line ${n + 2} of the file`)].join('\n'),
      vetting: { verdict: 'safe', reason: `zqu02 ${filler(80)}` },
    },
    tokens: ['zqu01', 'zqu02', 'zqu03', TAG_A],
    standing: [],
  },
  fetch: {
    kind: 'fetch',
    event: 'fetch.request',
    request: {
      request: 107, url: `https://zqf01.example/${'docs/'.repeat(300)}`, host: 'zqf02.example', summary: 'read the docs',
      ambient: range(6).map((n) => ({ authority: 'metadata-service', named: n === 5 ? 'zqf03' : `169.254.169.${n}` })),
    },
    tokens: ['zqf01', 'zqf02', 'zqf03'],
    standing: [],
  },
  server: {
    kind: 'server',
    event: 'server.request',
    request: {
      request: 108, language: 'zqs05', program: `/opt/zqs01/${'bin/'.repeat(150)}zqs02`, args: ['--zqs04'], argumentsLine: '--zqs04',
      workspace: `/work/${'project/'.repeat(40)}zqs03`, runsBuildTooling: true, declared: false, summary: 'start the rust server',
    },
    tokens: ['zqs01', 'zqs02', 'zqs03', 'zqs04', 'zqs05'],
    standing: [],
  },
  manifest: {
    kind: 'manifest',
    event: 'manifest.request',
    request: {
      request: 109, task: `zqm00 ${filler(60)}`,
      steps: range(60).map((n) => `${n + 1}. [act] ${n === 0 ? 'zqm01' : n === 59 ? 'zqm60' : 'step'} writes NOTES.md from log`),
    },
    tokens: ['zqm00', 'zqm01', 'zqm60'],
    standing: [],
  },
  exposure: {
    kind: 'exposure',
    event: 'exposure.request',
    request: {
      request: 110, path: 'zqe41.env', shownPath: 'zqe41.env', summary: 'send the env file',
      credentials: range(40).map((n) => `api key at line ${n + 1}: sk-…${pad(n)}${n === 0 ? ' zqe01' : n === 39 ? ' zqe40' : ''}`),
    },
    tokens: ['zqe01', 'zqe40', 'zqe41'],
    standing: [],
  },
  'mcp-server': {
    kind: 'mcp-server',
    event: 'mcp-server.request',
    request: {
      request: 111, alias: 'zqa07', transport: 'stdio', command: ['zqa01', ...range(20).map((n) => `--flag-${n}`)], url: null,
      program: '/usr/local/bin/zqa02', variables: [{ name: 'ZQA03', stored: true }],
      reads: range(20).map((n) => `/work/data/${n === 19 ? 'zqa04' : `folder-${n}`}`), directory: '/work/zqa05',
      digest: 'sha256:zqa09', requestedBy: 'zqa08/.mcp.json', changed: true, fetching: ['zqa06 fetches the package it runs each time it starts'],
    },
    tokens: ['zqa01', 'zqa02', 'ZQA03', 'zqa04', 'zqa05', 'zqa06', 'zqa07', 'zqa08', 'zqa09'],
    standing: [],
  },
  'mcp-tools': {
    kind: 'mcp-tools',
    event: 'mcp-tools.request',
    request: {
      request: 112, alias: 'zqt31', refused: 0, changed: false, vetting: { verdict: 'safe', reason: `zqt32 ${filler(80)}` },
      tools: range(30).map((n) => ({ name: n === 0 ? 'zqt01' : n === 29 ? 'zqt30' : `tool_${n}`, arguments: [{ text: 'path', choices: [] }], description: 'Reads a file.' })),
    },
    tokens: ['zqt01', 'zqt30', 'zqt31', 'zqt32'],
    standing: [],
  },
  'mcp-call': {
    kind: 'mcp-call',
    event: 'mcp-call.request',
    request: {
      request: 113, alias: 'files', tool: 'read', name: 'files:zqk31', description: 'Reads a file.', mayStand: true, askedForPrivateArguments: false,
      also: [[{ name: 'later', value: JSON.stringify('zqk32') }], [{ name: 'later', value: JSON.stringify('zqk33') }]],
      arguments: range(30).map((n) => ({ name: `arg${n}`, value: JSON.stringify(n === 0 ? 'zqk01' : n === 29 ? 'zqk30' : `value ${n}`) })),
    },
    tokens: ['zqk01', 'zqk30', 'zqk31', 'zqk32', 'zqk33'],
    standing: [],
  },
  'mcp-move': {
    kind: 'mcp-move',
    event: 'mcp-move.request',
    request: {
      request: 114, alias: 'files', declared: 'https://zqd01.example/mcp', authority: 'zqd03.example:443', mayRecord: true,
      destination: `https://zqd02.example/${'path/'.repeat(300)}`,
    },
    tokens: ['zqd01', 'zqd02', 'zqd03'],
    standing: [],
  },
  host: {
    kind: 'host',
    event: 'host.request',
    request: {
      request: 116,
      hosts: range(60).map((n) => `${n === 0 ? 'zqh01' : n === 59 ? 'zqh60' : `host-${n}`}.example.com`),
    },
    tokens: ['zqh01.example.com', 'zqh60.example.com'],
    standing: [],
  },
  // The path runs long enough to scroll, so the yes waits until its end has been on screen.
  path: {
    kind: 'path',
    event: 'path.request',
    request: {
      request: 118, write: true, why: 'the build reads its cache there',
      shownPath: `/zqw01/${'cache/'.repeat(300)}zqw02`,
    },
    tokens: ['zqw01', 'zqw02', 'read and write', 'Nothing is saved'],
    standing: [],
  },
  'plugin-hook': {
    kind: 'plugin-hook',
    event: 'plugin-hook.request',
    request: {
      request: 117, plugin: 'zqg01-plugin', moment: 'zqg02-moment', records: true, hidden: 2, hiddenNote: `zqg03 ${TWO_HIDDEN}`,
      argv: range(40).map((n) => (n === 0 ? 'zqg04' : n === 20 ? 'zqg05 and a second part' : n === 39 ? 'zqg06' : `--word-${n}`)),
    },
    tokens: ['zqg01', 'zqg02', 'zqg03', 'zqg04', 'zqg05', 'zqg06', 'Untrusted source', 'A yes is saved in'],
    // The moment has a row of its own, and the row that says when the program starts names it too.
    twice: ['zqg02'],
    standing: [],
  },
  ask: {
    kind: 'ask',
    event: 'ask.request',
    request: {
      request: 115,
      prompts: [{ header: 'Branch', question: 'Which branch should the notes go on?', rows: [{ index: 0, label: 'main', detail: null }, { index: 1, label: 'release', detail: null }], multiple: false, key: 'branch', place: null, last: true }],
    },
    tokens: [],
    standing: [],
    none: 'its answer is a choice among the planner’s own options or words the person typed, which grants nothing, and the terminal waits on no row of it either',
  },
}
