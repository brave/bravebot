import type { Bot } from '../shared/bots'

export async function settleBotModelWrite(
  written: Promise<Bot | null>,
  setProblem: (problem: string | null) => void,
  readBots: () => void | Promise<void>,
): Promise<boolean> {
  let refusal: string
  try {
    const saved = await written
    if (saved) {
      // Clear before the read: readBots may set a bots-file problem and does not clear.
      setProblem(null)
      await readBots()
      return true
    }
    refusal = String(new Error('Could not save the bot’s model.'))
  } catch (error) {
    refusal = String(error)
  }
  await readBots()
  setProblem(refusal)
  return false
}
