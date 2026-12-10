import type { EffortLevel, EffortReport } from '../shared/protocol'

/**
 * The report the picker shows once `level` has been chosen and `effort.set` is on its way.
 *
 * `effort.set` records the global level. Where the folder has a level of its own, that one decides
 * what a turn sends, so only `recorded` follows the choice and `inForce` stays as it was. The
 * spread keeps `sessionBegan`: choosing a level does not change what the session began with.
 */
export function afterPick(report: EffortReport, level: EffortLevel | null): EffortReport {
  return { ...report, recorded: level, inForce: report.overriddenByProject ? report.inForce : level }
}
