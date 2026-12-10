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

/**
 * The level a new conversation is sent: the folder's settings or record where one decides, and the
 * global record otherwise. The editable rows show `recorded` where nothing outranks it, so this is
 * the level the account's notice compares with the one its conversation began with.
 */
export function levelForNewConversations(report: EffortReport): EffortLevel | null {
  return report.outranked || report.overriddenByProject ? report.inForce : report.recorded
}

/** The note under the Reasoning rows, or null where there is none. */
export type EffortNote = 'settings' | 'takes-none' | 'project'

/**
 * Which note explains the Reasoning column. Settings that set the level come first, since they decide
 * whatever the model reads. Next is a model that takes no level: the rows are locked for that reason,
 * and a folder's level that "applies here" would be false for it.
 */
export function effortNote(report: EffortReport | null | undefined, takesNoLevel: boolean): EffortNote | null {
  if (report?.outranked) return 'settings'
  if (takesNoLevel) return 'takes-none'
  if (report?.overriddenByProject) return 'project'
  return null
}
