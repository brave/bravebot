import { useSyncExternalStore } from 'react'

/**
 * What the question about the accounts' models (CHATGPT-16, BACKEND-39) leaves beside the model
 * picker, where the composer is, rather than in a dialog that opens by itself.
 *
 * `offer` is the conversation whose question is out: the composer shows a button by its model
 * picker that opens the chooser, so the chooser takes focus only when the person asks for it
 * (UI-003). `unserved` is why no account offered a model, with the way to sign in again, said by the
 * model picker for as long as the accounts stand, after the toast that said it once has gone.
 */
export interface AccountModelState {
  offer: { handle: string; open: () => void } | null
  unserved: { warnings: readonly string[]; commands: readonly (string | null)[] } | null
}

let state: AccountModelState = { offer: null, unserved: null }
const listeners = new Set<() => void>()
const tell = () => { for (const listener of listeners) listener() }

export function setAccountModelOffer(offer: AccountModelState['offer']): void {
  if (state.offer === offer) return
  state = { ...state, offer }
  tell()
}

export function setAccountModelUnserved(unserved: AccountModelState['unserved']): void {
  if (state.unserved === unserved) return
  state = { ...state, unserved }
  tell()
}

export function accountModelState(): AccountModelState {
  return state
}

export function useAccountModelState(): AccountModelState {
  return useSyncExternalStore(
    (listener) => { listeners.add(listener); return () => { listeners.delete(listener) } },
    accountModelState,
  )
}

/**
 * The picker's warnings with the reasons no account offered a model added after them, each said
 * once: a reason the picker's own listing already gives is not repeated.
 */
export function withUnserved(
  warnings: readonly string[],
  commands: readonly (string | null)[] | undefined,
  unserved: AccountModelState['unserved'],
): { warnings: string[]; commands: (string | null)[] } {
  const said = [...warnings]
  const named = warnings.map((_, index) => commands?.[index] ?? null)
  for (const [index, warning] of (unserved?.warnings ?? []).entries()) {
    if (said.includes(warning)) continue
    said.push(warning)
    named.push(unserved?.commands[index] ?? null)
  }
  return { warnings: said, commands: named }
}
