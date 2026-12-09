import { useCallback, useEffect, useMemo, useState } from 'react'
import type { TipOfTheDayReport } from '../shared/protocol'
import { TipOfTheDay, turnOffTip } from './components/TipOfTheDay'
import { t as i18n } from './i18n'
import { call } from './rpc'
import type { Switch } from './usage-ping'

/**
 * The Tip of the Day welcome card and what keeps it in step with the setting.
 *
 * The card shows while `tipOfTheDay` is on. Turning it off from the card is kept through
 * `turnOffTip`, and a save that did not happen puts the card back and says so through `setProblem`.
 * General Settings reports a saved change through `onTipOfTheDayChanged`, so the card follows the
 * switch without a relaunch.
 */
export function useTipOfTheDay(setProblem: (problem: string | null) => void): {
  tipOfTheDayCard: React.ReactNode
  onTipOfTheDayChanged: (enabled: boolean) => void
} {
  const [tipReport, setTipReport] = useState<TipOfTheDayReport | null>(null)
  useEffect(() => {
    void call<TipOfTheDayReport>('tip_of_the_day.get').then((answer) => {
      if (answer && typeof answer.enabled === 'boolean' && answer.tip) setTipReport(answer)
    }).catch(() => {})
  }, [])
  const turnOffTipOfTheDay = useCallback(() => {
    setProblem(null)
    setTipReport((current) => {
      if (!current) return current
      void turnOffTip(
        (enabled) => window.bravebot.request<Switch<null> & { saved: boolean }>('tip_of_the_day.set', { enabled }),
        current,
      ).then(({ report, unsaved }) => {
        setTipReport(report)
        if (unsaved) setProblem(i18n.uiSettingsTipOfTheDayUnsaved())
      })
      return { ...current, enabled: false }
    })
  }, [setProblem])
  const onTipOfTheDayChanged = useCallback((enabled: boolean) => {
    setTipReport((old) => old ? { ...old, enabled } : old)
    if (enabled) {
      void call<TipOfTheDayReport>('tip_of_the_day.get').then((answer) => {
        if (answer && typeof answer.enabled === 'boolean' && answer.tip) setTipReport(answer)
      }).catch(() => {})
    }
  }, [])
  const tipOfTheDayCard = useMemo(() => tipReport?.enabled
    ? <TipOfTheDay report={tipReport} onTurnOff={turnOffTipOfTheDay} />
    : null, [tipReport, turnOffTipOfTheDay])
  return { tipOfTheDayCard, onTipOfTheDayChanged }
}
