// How the window lets go of the sessions it holds behind the one on screen.
//
// Deleting a conversation, deleting a project's chats and closing a row by right-click each close
// every handle the window holds on the chats they name. That loop lives in one place, `closeHandles`
// in App.tsx, so a change to how a background handle is let go reaches all three. The faults rejected
// here are a copy of the loop left in a caller, a `closeHandles` that stops redrawing the open
// sessions after a background handle is closed, and a caller whose dependency list names
// `closeSession` instead of `closeHandles`, so React keeps an old `closeHandles` in the callback.
import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const app = readFileSync('src/renderer/App.tsx', 'utf8')

/** The text of one `useCallback` definition, from its `const name =` to the next blank line. */
function definition(name) {
  const start = app.indexOf(`const ${name} = useCallback(`)
  assert.ok(start > 0, `${name} is defined`)
  const end = app.indexOf('\n\n', start)
  assert.ok(end > start)
  return app.slice(start, end)
}

test('the loop that closes background handles is written once, in closeHandles', () => {
  const closes = [...app.matchAll(/call\('session\.close', \{ session: item\.handle \}\)/g)]
  assert.equal(closes.length, 1, 'the close of a held handle is written once')
  const body = definition('closeHandles')
  assert.match(body, /async \(held: Live\[\]\)/)
  assert.match(body, /item\.handle === handleRef\.current/)
  assert.match(body, /await closeSession\(\)/)
  assert.match(body, /await call\('session\.close', \{ session: item\.handle \}\)\.catch\(\(\) => undefined\)/)
  assert.match(body, /openedLives\.current\.delete\(item\.handle\)/)
  assert.match(body, /\}, \[closeSession\]\)$/)
})

test('closeHandles redraws the open sessions once for each background handle it closes', () => {
  const body = definition('closeHandles')
  const background = body.slice(body.indexOf('else'))
  assert.equal([...background.matchAll(/refreshLives\(\(n\) => n \+ 1\)/g)].length, 1)
  assert.ok(
    background.indexOf('openedLives.current.delete') < background.indexOf('refreshLives'),
    'the handle is gone from the map before the redraw reads it',
  )
})

test('deleteConversation, purgeProject and closeNamed each close what they hold through closeHandles', () => {
  for (const name of ['deleteConversation', 'purgeProject', 'closeNamed']) {
    const body = definition(name)
    assert.equal([...body.matchAll(/await closeHandles\(held\)/g)].length, 1, `${name} closes through closeHandles`)
    assert.doesNotMatch(body, /session\.close|openedLives\.current\.delete|closeSession/, `${name} keeps no copy of the loop`)
    assert.match(body, /\[[^\]]*\bcloseHandles\b[^\]]*\],?\s*\)$/, `${name} depends on closeHandles`)
  }
})

test('retireBot still closes the open session directly', () => {
  const body = definition('retireBot')
  assert.match(body, /await closeSession\(\)/)
  assert.match(body, /\[closeSession, /)
})
