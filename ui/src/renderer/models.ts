/**
 * The model a conversation shows. A pick made for one conversation only lasts while that
 * conversation is open, as `/model session` does: nothing here is stored, so a reopened
 * conversation opens on the pick `model.set` or `/model` recorded (BACKEND-11).
 */
export interface ShownModel {
  model: string | null
}

/**
 * The model an earlier build of this window stored for one conversation, under
 * `bravebot.picked-model:`, or `null` where it stored none. That build kept a pick per conversation,
 * so a conversation it was picked for reopens on it. It is read for that conversation alone and
 * never written: it is not the pick for new chats, and a pick made now is kept in memory.
 */
export function earlierPickedModel(directory: string, id: string): string | null {
  try {
    return localStorage.getItem(`bravebot.picked-model:${JSON.stringify([directory, id])}`) || null
  } catch {
    return null
  }
}

/**
 * The model a reopened conversation shows: a bot's own, since a definition's model outranks a
 * recorded pick; else the pick an earlier build stored for this conversation
 * ([`earlierPickedModel`]); else the model in force that `session.open` reported.
 */
export function reopenedModel(
  botModel: string | null | undefined,
  earlier: string | null,
  reported: string | null,
): ShownModel {
  return { model: botModel ?? earlier ?? reported }
}

/** What a conversation shows once the person picks `model`. */
export function pickModel<T extends ShownModel>(shown: T, model: string | null): T {
  return { ...shown, model }
}
