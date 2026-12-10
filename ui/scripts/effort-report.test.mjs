// The picker's report after a pick (the global record) where a project level decides what turns send.
import test from 'node:test'
import assert from 'node:assert/strict'
import { loadSync } from './render-support.mjs'

const { afterPick, effortNote, levelForNewConversations } = loadSync('src/renderer/effort-report.ts')

const report = (over = {}) => ({ recorded: 'high', inForce: 'high', outranked: false, overriddenByProject: false, ...over })

test('a pick changes the recorded level and the level in force where no project level exists', () => {
  assert.deepEqual(afterPick(report(), 'low'), report({ recorded: 'low', inForce: 'low' }))
  assert.deepEqual(afterPick(report(), null), report({ recorded: null, inForce: null }))
})

test('a pick changes only the recorded level where the project level decides', () => {
  const overridden = report({ recorded: 'high', inForce: 'low', overriddenByProject: true })
  assert.deepEqual(afterPick(overridden, 'max'), { ...overridden, recorded: 'max' })
  assert.equal(afterPick(overridden, 'max').inForce, 'low', 'the project level is still what turns send')
  assert.equal(afterPick(overridden, null).inForce, 'low', 'Default does not clear the project level either')
  const none = report({ recorded: 'high', inForce: null, overriddenByProject: true })
  assert.equal(afterPick(none, 'max').inForce, null, 'a project that chose no level still sends none')
})

test('the session level is kept across a pick', () => {
  assert.equal(afterPick(report({ sessionBegan: 'medium' }), 'low').sessionBegan, 'medium')
})

test('a model that takes no level is said so even where the project has a level', () => {
  const overridden = report({ inForce: 'low', overriddenByProject: true })
  assert.equal(effortNote(overridden, true), 'takes-none', 'the project level does not apply to a model that reads none')
  assert.equal(effortNote(overridden, false), 'project')
  assert.equal(effortNote(report(), true), 'takes-none')
  assert.equal(effortNote(report(), false), null)
  assert.equal(effortNote(report({ outranked: true }), true), 'settings', 'a folder file that sets the level is said first')
  assert.equal(effortNote(null, false), null)
})

test('a new conversation is sent the level in force, not the editable global record', () => {
  assert.equal(levelForNewConversations(report({ recorded: 'high', inForce: 'high' })), 'high')
  assert.equal(levelForNewConversations(report({ recorded: 'high', inForce: 'low', overriddenByProject: true })), 'low', 'the project level decides')
  assert.equal(levelForNewConversations(report({ recorded: 'high', inForce: null, overriddenByProject: true })), null, 'a project that chose no level sends none')
  assert.equal(levelForNewConversations(report({ recorded: 'high', inForce: 'max', outranked: true })), 'max', 'the folder settings decide')
  assert.equal(levelForNewConversations(report({ recorded: 'low', inForce: 'low' })), 'low')
})
