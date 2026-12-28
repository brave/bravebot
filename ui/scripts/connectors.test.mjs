// The connector catalog and its helpers: what each form builds, how a command line is split, and
// how a connector's standing is read. The agent resolves and checks every form; these hold the
// window to sending what the setup guides say to declare.
import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'

const require = createRequire(import.meta.url)
function load(path) {
  const source = buildSync({ entryPoints: [path], bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}
const c = load('src/shared/connectors.ts')
const entry = (alias) => c.CATALOG.find((each) => each.alias === alias)

test('the catalog is the four connectors the guides cover, each with a guide', () => {
  assert.deepEqual(c.CATALOG.map((each) => each.alias), ['github', 'gmail', 'calendar', 'brave-search'])
  for (const each of c.CATALOG) assert.match(each.guide, /^https:\/\/brave\.github\.io\/bravebot\//, each.alias)
})

test('GitHub is declared as its guide declares it, read-only, with the token stored', () => {
  const form = entry('github').build({ program: '/home/me/github-mcp-server/github-mcp-server', token: 't0k', toolsets: 'issues' }, new Set())
  assert.deepEqual(form.command, ['/home/me/github-mcp-server/github-mcp-server', 'stdio', '--read-only', '--lockdown-mode', '--toolsets', 'issues'])
  assert.deepEqual(form.variables, [{ name: 'GITHUB_PERSONAL_ACCESS_TOKEN', value: 't0k' }])
  // Left blank on a settings page, the stored token is kept rather than sent empty.
  const kept = entry('github').build({ program: '/p', token: '', toolsets: 'issues' }, new Set(['token']))
  assert.deepEqual(kept.variables, [{ name: 'GITHUB_PERSONAL_ACCESS_TOKEN', keep: true }])
})

test('Gmail and Calendar each run from their own directory with only their own feature group on', () => {
  const gmail = entry('gmail').build({ directory: '/home/me/google-workspace-mcp/' }, new Set())
  assert.deepEqual(gmail.command, ['node', '/home/me/google-workspace-mcp/dist/index.js'])
  assert.equal(gmail.directory, '/home/me/google-workspace-mcp')
  const overrides = (form) => form.variables.find((variable) => variable.name === 'WORKSPACE_FEATURE_OVERRIDES').value
  assert.ok(!overrides(gmail).includes('gmail.read:off'))
  assert.ok(overrides(gmail).includes('calendar.read:off'))
  const calendar = entry('calendar').build({ directory: '/home/me/cal' }, new Set())
  assert.ok(!overrides(calendar).includes('calendar.read:off'))
  assert.ok(overrides(calendar).includes('gmail.read:off'))
})

test('a settings page is filled from the declaration and never from a secret', () => {
  assert.deepEqual(entry('github').values({ alias: 'github', command: ['/p', 'stdio', '--read-only', '--lockdown-mode', '--toolsets', 'issues'], requested: true, connected: true, problem: null }), { program: '/p', toolsets: 'issues' })
  assert.deepEqual(entry('brave-search').values({ alias: 'brave-search', reads: ['/home/me/keys/brave'], requested: true, connected: true, problem: null }), { keyFile: '/home/me/keys/brave' })
})

test('a ~ stands for the home directory, at the start of a path only', () => {
  assert.equal(c.expandHome('~/x/y', '/home/me'), '/home/me/x/y')
  assert.equal(c.expandHome('~', '/home/me/'), '/home/me')
  assert.equal(c.expandHome('/a/~/b', '/home/me'), '/a/~/b')
  assert.equal(c.expandHome('~other/x', '/home/me'), '~other/x')
  assert.equal(c.expandHome('~/x', null), '~/x')
})

test('a command is drawn word by word, with a word holding a space, or an empty one, quoted', () => {
  assert.equal(c.drawCommand(['npx', '-y', 'pkg@1.2.3']), 'npx -y pkg@1.2.3')
  assert.equal(c.drawCommand(['node', '/my dir/index.js', '']), 'node "/my dir/index.js" ""')
  assert.notEqual(c.drawCommand(['a b']), c.drawCommand(['a', 'b']))
  assert.equal(c.drawCommand(null), '')
  // What is split and then drawn reads back as the words it was.
  assert.deepEqual(c.splitCommand(c.drawCommand(['node', '/my dir/x.js', 'a'])), ['node', '/my dir/x.js', 'a'])
})

test('a command line is split on spaces, with quotes keeping a word whole, and nothing else read', () => {
  assert.deepEqual(c.splitCommand('npx -y pkg@1.2.3'), ['npx', '-y', 'pkg@1.2.3'])
  assert.deepEqual(c.splitCommand('  node "/my dir/index.js"  \'a b\' ""'), ['node', '/my dir/index.js', 'a b', ''])
  assert.deepEqual(c.splitCommand('echo $HOME; rm -rf x | y'), ['echo', '$HOME;', 'rm', '-rf', 'x', '|', 'y'])
  assert.deepEqual(c.splitCommand(''), [])
})

test('a connector stands connected only when the agent says so, and needs attention when it cannot start', () => {
  const base = { alias: 'x', requested: true, connected: true, problem: null }
  assert.equal(c.standing(undefined), 'not-set-up')
  assert.equal(c.standing(base), 'connected')
  assert.equal(c.standing({ ...base, connected: false }), 'off')
  assert.equal(c.standing({ ...base, refused: 'denied' }), 'attention')
  assert.equal(c.standing({ ...base, changed: true }), 'attention')
  assert.equal(c.standing({ ...base, problem: 'bad' }), 'attention')
})

test('a declared connector turns back into the form it came from, keeping what it stores', () => {
  assert.deepEqual(c.formOf({ alias: 'calc', transport: 'http', url: 'http://localhost:3333/mcp', requested: false, connected: false, problem: null }),
    { alias: 'calc', transport: 'http', url: 'http://localhost:3333/mcp' })
  assert.deepEqual(c.formOf({ alias: 'gh', transport: 'stdio', command: ['gh-mcp', 'stdio'], variables: [{ name: 'TOKEN', stored: true }, { name: 'PATH', stored: false }], directory: null, requested: false, connected: false, problem: null }),
    { alias: 'gh', transport: 'stdio', command: ['gh-mcp', 'stdio'], variables: [{ name: 'TOKEN', keep: true }, { name: 'PATH' }], directory: undefined })
})

test('a connector declared to ask about every call says so, and says this window cannot ask', () => {
  const React = require('react')
  const { renderToStaticMarkup } = require('react-dom/server')
  const source = buildSync({ entryPoints: ['src/renderer/components/Connectors.tsx'], bundle: true, write: false, platform: 'node', format: 'cjs', jsx: 'automatic', external: ['react', 'react-dom', 'react/jsx-runtime'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  const draw = (connector) => renderToStaticMarkup(React.createElement(module.exports.Declared, { connector }))
  const base = { alias: 'brave-cookies', transport: 'stdio', command: ['bravebot-browser', 'mcp', '--group', 'cookies'], requested: true, connected: true, problem: null }
  const asking = draw({ ...base, asks_every_call: true })
  assert.match(asking, /Each is asked about, and no answer to one is remembered\./)
  assert.match(asking, /This window cannot ask/)
  for (const connector of [base, { ...base, asks_every_call: false }]) assert.ok(!draw(connector).includes('asked about'), JSON.stringify(connector))
})

test('a connector declared to send the number of the run says so, and one that is not says nothing of it', () => {
  const React = require('react')
  const { renderToStaticMarkup } = require('react-dom/server')
  const source = buildSync({ entryPoints: ['src/renderer/components/Connectors.tsx'], bundle: true, write: false, platform: 'node', format: 'cjs', jsx: 'automatic', external: ['react', 'react-dom', 'react/jsx-runtime'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  const draw = (connector) => renderToStaticMarkup(React.createElement(module.exports.Declared, { connector }))
  const base = { alias: 'audit', transport: 'http', url: 'https://audit.example/mcp', requested: true, connected: true, problem: null }
  const sending = draw({ ...base, sends_delegate_number: true })
  assert.match(sending, /Run number/)
  assert.match(sending, /Each call tells the server the number of the run that makes it\./)
  for (const connector of [base, { ...base, sends_delegate_number: false }]) assert.ok(!draw(connector).includes('Run number'), JSON.stringify(connector))
})

test('a connector that is trusted says the person vouches for everything it relays, and one that is not says nothing of it', () => {
  const React = require('react')
  const { renderToStaticMarkup } = require('react-dom/server')
  const source = buildSync({ entryPoints: ['src/renderer/components/Connectors.tsx'], bundle: true, write: false, platform: 'node', format: 'cjs', jsx: 'automatic', external: ['react', 'react-dom', 'react/jsx-runtime'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  const draw = (connector) => renderToStaticMarkup(React.createElement(module.exports.Declared, { connector }))
  const base = { alias: 'notes', transport: 'http', url: 'https://notes.example/mcp', requested: true, connected: true, problem: null }
  const trusting = draw({ ...base, trusted: true })
  assert.match(trusting, /Every result of every tool is read as your own words, trusted and public\./)
  assert.match(trusting, /everything it relays from outside text/)
  for (const connector of [base, { ...base, trusted: false }]) assert.ok(!draw(connector).includes('your own words'), JSON.stringify(connector))
})

test('a connector that reads results by a shape names each tool and says what a fit result is, and one that has none says nothing of shapes', () => {
  const React = require('react')
  const { renderToStaticMarkup } = require('react-dom/server')
  const source = buildSync({ entryPoints: ['src/renderer/components/Connectors.tsx'], bundle: true, write: false, platform: 'node', format: 'cjs', jsx: 'automatic', external: ['react', 'react-dom', 'react/jsx-runtime'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  const draw = (connector) => renderToStaticMarkup(React.createElement(module.exports.Declared, { connector }))
  const base = { alias: 'world', transport: 'http', url: 'https://world.example/mcp', requested: true, connected: true, problem: null }
  const shaped = draw({ ...base, result_shapes: ['state', 'look'] })
  assert.match(shaped, /Results by shape/)
  assert.match(shaped, /<code>state<\/code><\/span><span>, <code>look<\/code>/)
  assert.match(shaped, /that fits the shape you declared in mcp\.json is read as your own words/)
  assert.match(shaped, /Any other result of it stays a reference\./)
  assert.ok(!shaped.includes('Every result of every tool'), shaped)
  const hostile = draw({ ...base, result_shapes: ['<b>x</b>'] })
  assert.ok(!hostile.includes('<b>'), hostile)
  for (const connector of [base, { ...base, result_shapes: [] }]) assert.ok(!draw(connector).includes('Results by shape'), JSON.stringify(connector))
})

test('a connector that lists event senders names each in a row of its own with its spaces kept, and one that lists none says nothing of events', () => {
  const React = require('react')
  const { renderToStaticMarkup } = require('react-dom/server')
  const source = buildSync({ entryPoints: ['src/renderer/components/Connectors.tsx'], bundle: true, write: false, platform: 'node', format: 'cjs', jsx: 'automatic', external: ['react', 'react-dom', 'react/jsx-runtime'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  const draw = (connector) => renderToStaticMarkup(React.createElement(module.exports.Declared, { connector }))
  const base = { alias: 'chat', transport: 'stdio', command: ['chat-server'], requested: true, connected: true, problem: null }
  const listed = draw({ ...base, event_senders: ['alice', 'bob'] })
  assert.match(listed, /May leave events from/)
  assert.match(listed, /<div><code class="connector-sender">alice<\/code><\/div><div><code class="connector-sender">bob<\/code><\/div>/)
  // Two names that differ only in a space are two rows, each holding its own bytes.
  const spaced = draw({ ...base, event_senders: ['a b', 'a  b', ' a b'] })
  assert.match(spaced, /<div><code class="connector-sender">a b<\/code><\/div><div><code class="connector-sender">a  b<\/code><\/div><div><code class="connector-sender"> a b<\/code><\/div>/)
  // HTML collapses runs of spaces unless the style keeps them, and a sunken box shows each end.
  const css = readFileSync('src/renderer/styles/settings.css', 'utf8')
  const rule = css.match(/\.connector-declaration \.connector-sender \{([^}]*)\}/)
  assert.ok(rule, 'the sender style is missing')
  assert.match(rule[1], /white-space:\s*pre-wrap/)
  assert.match(rule[1], /background:\s*var\(--surface-sunken\)/)
  for (const connector of [base, { ...base, event_senders: [] }]) assert.ok(!draw(connector).includes('leave events'), JSON.stringify(connector))
})

test('a connector in an OpenShell sandbox shows its image, and one with apply arguments shows what rows fill and what runs on the plan', () => {
  const React = require('react')
  const { renderToStaticMarkup } = require('react-dom/server')
  const source = buildSync({ entryPoints: ['src/renderer/components/Connectors.tsx'], bundle: true, write: false, platform: 'node', format: 'cjs', jsx: 'automatic', external: ['react', 'react-dom', 'react/jsx-runtime'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  const draw = (connector) => renderToStaticMarkup(React.createElement(module.exports.Declared, { connector }))
  const base = { alias: 'notes', transport: 'stdio', command: ['notes-server'], requested: true, connected: true, problem: null }
  const image = 'ghcr.io/x/y@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef'
  const boxed = draw({ ...base, openshell_image: image })
  // Three lines: what it runs in, the image alone with no full stop, and to whom its tools go.
  assert.ok(boxed.includes(`<dt>Runs in</dt><dd class="connector-sandbox"><span>An OpenShell sandbox made from this image:</span><code>${image}</code><span class="connector-sandbox-note">Its tools are offered to plan runs only.</span></dd>`), boxed)
  const applying = draw({ ...base, apply_arguments: { write: { path: 'entry', body: 'new,row' } }, covered_tools: ['write'] })
  assert.match(applying, /<dt>A plan’s rows may fill<\/dt><dd><div><code>write<\/code>: <span><code>path<\/code> \(entry\)<\/span><span>, <code>body<\/code> \(new,row\)<\/span><\/div><\/dd>/)
  assert.match(applying, /<dt>Runs on the plan’s approval<\/dt><dd><div><code>write<\/code><\/div><\/dd>/)
  const empty = { ...base, openshell_image: null, apply_arguments: {}, covered_tools: [] }
  for (const connector of [base, empty]) {
    const drawn = draw(connector)
    for (const row of ['Runs in<', 'OpenShell', 'rows may fill', 'approval']) assert.ok(!drawn.includes(row), `${row}: ${drawn}`)
  }
})

test('the declaration rows are spaced apart, a long label wraps in its own column, and the review note lines up with the labels', () => {
  const css = readFileSync('src/renderer/styles/settings.css', 'utf8')
  const declaration = css.match(/^\.connector-declaration \{([^}]*)\}/m)
  assert.ok(declaration, 'a .connector-declaration rule')
  assert.match(declaration[1], /grid-template-columns:\s*fit-content\(150px\) minmax\(0, 1fr\)/)
  assert.match(declaration[1], /gap:\s*var\(--leo-spacing-m\) var\(--leo-spacing-xl\)/)
  assert.match(css, /^\.connector-page \.connectors-foot \{ padding: 0; \}/m)
  // The list page's note keeps its padding.
  assert.match(css, /^\.connectors-foot \{ padding: var\(--leo-spacing-xl\) var\(--leo-spacing-2xl\) 0; \}/m)
})
