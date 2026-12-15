// Type-only checks of the session RPC parameters. `tsc --noEmit` compiles this file: a call below that
// should be accepted and is not fails the build, and so does a `@ts-expect-error` line that is
// accepted. Nothing imports it and it runs nothing.
import { callSession } from '../renderer/rpc'

export async function acceptedCalls(): Promise<void> {
  await callSession('session.btw', { session: 's', question: 'q', model: null })
  await callSession('session.btw', { session: 's', question: 'q', model: 'm', pastes: [], drops: [], files: [{ marker: 'm', name: 'n' }] })
  await callSession('session.recap', { session: 's', model: null })
  await callSession('session.aside.cancel', { session: 's' })
  await callSession('session.goal', { session: 's', argument: 'a', files: [], pictures: [] })
  await callSession('session.goal.continue', { session: 's' })
  await callSession('session.limit', { session: 's' })
  await callSession('session.limit', { session: 's', limit: null })
  await callSession('session.variant', { session: 's' })
  await callSession('session.variant', { session: 's', model: null, variant: 'high' })
  await callSession('session.agent', { session: 's', name: null })
}

export async function rejectedCalls(): Promise<void> {
  // @ts-expect-error `question` is required
  await callSession('session.btw', { session: 's', model: null })
  // @ts-expect-error `model` is a string or null
  await callSession('session.variant', { session: 's', model: 5 })
  // @ts-expect-error `argument` is required
  await callSession('session.goal', { session: 's' })
  // @ts-expect-error `limit` is a string or null
  await callSession('session.limit', { session: 's', limit: 5 })
  // @ts-expect-error not a method `SessionRequests` lists
  await callSession('session.nope', { session: 's' })
}
