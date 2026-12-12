import { useCallback, useEffect, useState } from 'react'
import { call } from './rpc'

/** The two bridge methods one startup notice uses. Each notice names its own pair, so none is shared. */
export interface StartupNoticeMethods {
  /** Answers `{ due?: boolean }`: whether the notice has still to be told. */
  due: string
  /** Records the notice as told. Called as the notice is drawn. */
  mark: string
}

/**
 * A notice the window says once, at startup. It starts hidden and asks the bridge whether it is
 * due. Only an answer of `true` shows it, and the notice is marked as told after it is shown, so
 * a person who could not see it is not counted as told. A failed question shows and marks nothing.
 * A failed mark leaves the notice shown.
 *
 * Returns whether to draw the notice and a stable callback that hides it. The hook holds no
 * method name of its own, and two uses of it do not share state.
 */
export function useStartupNotice({ due, mark }: StartupNoticeMethods): { shown: boolean; dismiss: () => void } {
  const [shown, setShown] = useState(false)
  useEffect(() => {
    let live = true
    void call<{ due?: boolean }>(due).then((answer) => {
      if (answer.due !== true) return
      if (!live) return
      setShown(true)
      void call(mark).catch(() => {})
    }).catch(() => {})
    return () => { live = false }
  }, [due, mark])
  const dismiss = useCallback(() => setShown(false), [])
  return { shown, dismiss }
}
