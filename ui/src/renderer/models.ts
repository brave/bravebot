/**
 * The model a conversation shows. A pick made for one conversation only lasts while that
 * conversation is open, as `/model session` does: nothing here is stored, so a reopened
 * conversation opens on the pick `model.set` or `/model` recorded (BACKEND-11).
 */
export interface ShownModel {
  model: string | null
  /**
   * Whether the person picked `model` while this conversation is open, which keeps the question
   * about the accounts' models from being asked of it (BACKEND-39). Held in memory only, so a
   * reopened conversation starts with none.
   */
  modelPicked?: boolean
}

/**
 * The model a reopened conversation shows: a bot's own, since a definition's model outranks a
 * recorded pick, else the model in force that `session.open` reported.
 */
export function reopenedModel(botModel: string | null | undefined, reported: string | null): ShownModel {
  return { model: botModel ?? reported, modelPicked: false }
}

/**
 * Display names learned outside the model picker's own list, such as from the question about the
 * accounts' models, so the picker's button shows a picked model by its name before it loads a list.
 */
const knownNames = new Map<string, string>()

export function nameModel(id: string, name: string): void {
  if (name && name !== id) knownNames.set(id, name)
}

/** The display name learned for `id` by `nameModel`, or `null`. */
export function knownModelName(id: string | null): string | null {
  return id === null ? null : knownNames.get(id) ?? null
}

/** What a conversation shows once the person picks `model`, the one way `modelPicked` becomes true. */
export function pickModel<T extends ShownModel>(shown: T, model: string | null): T {
  return { ...shown, model, modelPicked: true }
}
