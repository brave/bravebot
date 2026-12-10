import { useState } from 'react'
import type { TipOfTheDayReport } from '../../shared/protocol'
import { t } from '../i18n'
import { Button, Icon } from '../nala'
import { changeUsagePing, type Switch } from '../usage-ping'
import { IconButton } from './IconButton'

/** Resolve the active tip index given a bridge-supplied starting index, navigation offset, and catalog length. */
export function tipIndexAt(baseIndex: number, offset: number, total: number): number {
  return ((baseIndex + offset) % total + total) % total
}

/**
 * Persist turning Tip of the Day off through the shared `changeUsagePing` outcome helper so the
 * welcome card and General Settings interpret `saved: false` and rejections identically.
 */
export async function turnOffTip(
  request: (enabled: boolean) => Promise<{ ok?: Switch<null> & { saved: boolean }; error?: { code: string; message: string } }>,
  report: TipOfTheDayReport,
): Promise<{ report: TipOfTheDayReport; unsaved: boolean }> {
  const next = await changeUsagePing(request, report, false)
  return { report: { ...report, enabled: next.report.enabled }, unsaved: next.unsaved }
}

/**
 * Curated daily feature tip shown on the welcome screen when enabled.
 *
 * The catalog and today's index come from `tip_of_the_day.get` in `bravebot-ui-bridge`, so the
 * desktop window and the terminal share the same tips and rotation schedule.
 */
export function TipOfTheDay({ report, onTurnOff, initialOffset = 0, onOffset }: {
  report: TipOfTheDayReport
  onTurnOff: () => void
  initialOffset?: number
  /** Told the new offset after each Previous or Next, so an owner that unmounts the card can restore it. */
  onOffset?: (offset: number) => void
}): React.JSX.Element | null {
  const [offset, setOffset] = useState(initialOffset)
  const browse = (step: number): void => {
    setOffset(offset + step)
    onOffset?.(offset + step)
  }
  const tips = report.tips.length > 0 ? report.tips : [report.tip]
  if (tips.length === 0) return null

  const total = tips.length
  const currentIndex = tipIndexAt(report.index, offset, total)
  const tip = tips[currentIndex]
  if (!tip) return null

  return (
    <section className="tip-card" aria-labelledby="tip-of-the-day-title" data-test="tip-of-the-day">
      <div className="tip-head">
        <span className="tip-badge">
          <Icon name="idea" />
          <span>{t.uiTipOfTheDayLabel()}</span>
        </span>
        {total > 1 && (
          <div className="tip-nav">
            <IconButton
              icon="carat-left"
              label={t.uiTipOfTheDayPrevious()}
              size="tiny"
              data-test="tip-prev"
              onClick={() => browse(-1)}
            />
            <IconButton
              icon="carat-right"
              label={t.uiTipOfTheDayNext()}
              size="tiny"
              data-test="tip-next"
              onClick={() => browse(1)}
            />
          </div>
        )}
      </div>
      <h2 id="tip-of-the-day-title" className="tip-title">{tip.title}</h2>
      <p className="tip-body">{tip.body}</p>
      <div className="tip-foot">
        {tip.docUrl ? (
          <a
            className="tip-doc-link"
            href={tip.docUrl}
            target="_blank"
            rel="noopener noreferrer nofollow"
            data-test="tip-doc-link"
            data-tooltip={tip.docUrl}
          >
            <span>{t.uiTipOfTheDayDocs()}</span>
            <Icon name="launch" />
          </a>
        ) : <span />}
        <Button
          kind="plain-faint"
          size="tiny"
          className="tip-turn-off"
          data-test="tip-turn-off"
          onClick={onTurnOff}
        >
          {t.uiTipOfTheDayTurnOff()}
        </Button>
      </div>
    </section>
  )
}
