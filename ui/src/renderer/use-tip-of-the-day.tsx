import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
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
  // The tip the person browsed to, kept here because the card unmounts while a save is in flight and
  // a failed save puts it back where they were reading.
  const browsed = useRef(0)
  useEffect(() => {
    void call<TipOfTheDayReport>('tip_of_the_day.get').then((answer) => {
      if (answer && typeof answer.enabled === 'boolean' && answer.tip) setTipReport(answer)
    }).catch(() => {})
  }, [])
  const turnOffTipOfTheDay = useCallback(() => {
    if (!tipReport) return
    setProblem(null)
    setTipReport({ ...tipReport, enabled: false })
    void turnOffTip(
      (enabled) => window.bravebot.request<Switch<null> & { saved: boolean }>('tip_of_the_day.set', { enabled }),
      tipReport,
    ).then(({ report, unsaved }) => {
      setTipReport(report)
      if (unsaved) setProblem(i18n.uiSettingsTipOfTheDayUnsaved())
    })
  }, [setProblem, tipReport])
  const onTipOfTheDayChanged = useCallback((enabled: boolean) => {
    setTipReport((old) => old ? { ...old, enabled } : old)
    if (enabled) {
      browsed.current = 0
      void call<TipOfTheDayReport>('tip_of_the_day.get').then((answer) => {
        if (answer && typeof answer.enabled === 'boolean' && answer.tip) setTipReport(answer)
      }).catch(() => {})
    }
  }, [])
  const tipOfTheDayCard = useMemo(() => tipReport?.enabled
    ? <TipOfTheDay report={tipReport} onTurnOff={turnOffTipOfTheDay}
        initialOffset={browsed.current} onOffset={(offset) => { browsed.current = offset }} />
    : null, [tipReport, turnOffTipOfTheDay])
  return { tipOfTheDayCard, onTipOfTheDayChanged }
}
