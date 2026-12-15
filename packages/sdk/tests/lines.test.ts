import assert from 'node:assert/strict'
import { test } from 'node:test'
import { LineSplitter, parseLine } from '../src/lines.js'

const TEXT = 'héllo ✓ 🙂'

test('a line is read whole when a chunk ends inside a multi-byte character, whatever byte the cut is at', () => {
  const line = JSON.stringify({ reply: TEXT })
  const bytes = Buffer.from(`${line}\n`, 'utf8')
  for (let cut = 1; cut < bytes.length; cut += 1) {
    const splitter = new LineSplitter()
    const lines = [...splitter.push(bytes.subarray(0, cut)), ...splitter.push(bytes.subarray(cut))]
    assert.deepEqual(lines, [line], `cut at byte ${cut}`)
    assert.deepEqual(splitter.end(), [])
  }
})

test('a line is read whole when every chunk is one byte', () => {
  const line = JSON.stringify({ reply: TEXT })
  const bytes = Buffer.from(`${line}\n`, 'utf8')
  const splitter = new LineSplitter()
  const lines: string[] = []
  for (const byte of bytes) lines.push(...splitter.push(Buffer.from([byte])))
  assert.deepEqual(lines, [line])
  assert.equal((JSON.parse(lines[0] as string) as { reply: string }).reply, TEXT)
})

test('a character cut at the end of the stream is not given as a half character, and the line before it is kept', () => {
  const bytes = Buffer.from('{"a":1}\n✓', 'utf8')
  const splitter = new LineSplitter()
  assert.deepEqual(splitter.push(bytes.subarray(0, bytes.length - 1)), ['{"a":1}'])
  const rest = splitter.end()
  assert.equal(rest.length, 1)
  assert.equal((rest[0] as string).includes('✓'), false)
})

test('only a newline ends a line, so U+2028 inside a line does not split it', () => {
  const splitter = new LineSplitter()
  const lines = splitter.push(Buffer.from('{"a":"x\u2028y"}\n{"b":2}\n', 'utf8'))
  assert.deepEqual(lines, ['{"a":"x\u2028y"}', '{"b":2}'])
})

test('a line cut inside a character is parsed to the text that was written', () => {
  const bytes = Buffer.from(`${JSON.stringify({ schema: 1, event: 'call', target: TEXT })}\n`, 'utf8')
  const inside = bytes.indexOf(Buffer.from('✓', 'utf8')) + 1
  const splitter = new LineSplitter()
  const lines = [...splitter.push(bytes.subarray(0, inside)), ...splitter.push(bytes.subarray(inside))]
  assert.equal(lines.length, 1)
  const message = parseLine(lines[0] as string, 1)
  assert.equal(message.type, 'event')
  assert.equal((message as { event: { target: string } }).event.target, TEXT)
})
