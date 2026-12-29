import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { ROW_KINDS, STATUSES, SUPPORTED_APPROVALS } from '../src/common/index.js'
import { FIXTURES } from './support/scenario.js'

const contract = JSON.parse(readFileSync(join(FIXTURES, 'wire-contract.json'), 'utf8')) as {
  capability: { approvals: string[] } & Record<string, unknown>
  actionTargets: Record<string, unknown>
  statuses: string[]
  rowKinds: string[]
  update: unknown
  snapshot: unknown
}

/** The Rust test `the_client_wire_contract_matches_the_rust_types` writes this file from the Rust types. */
test('the client enumerations equal the Rust ones', () => {
  assert.deepEqual([...STATUSES], contract.statuses)
  assert.deepEqual([...ROW_KINDS], contract.rowKinds)
  assert.deepEqual([...SUPPORTED_APPROVALS], contract.capability.approvals)
})
