/**
 * The model a conversation shows. A pick made for one conversation only lasts while that
 * conversation is open, as `/model session` does: nothing here is stored, so a reopened
 * conversation opens on the pick `model.set` or `/model` recorded (BACKEND-11).
 */
export interface ShownModel {
  model: string | null
}

/**
 * The model a reopened conversation shows: a bot's own, since a definition's model outranks a
 * recorded pick, else the model in force that `session.open` reported.
 */
export function reopenedModel(botModel: string | null | undefined, reported: string | null): ShownModel {
  return { model: botModel ?? reported }
}

/** What a conversation shows once the person picks `model`. */
export function pickModel<T extends ShownModel>(shown: T, model: string | null): T {
  return { ...shown, model }
}
