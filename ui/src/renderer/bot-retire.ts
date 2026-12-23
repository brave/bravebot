/**
 * Show an archive or a restore that failed, after the list is read again.
 *
 * The read can clear a banner, so the failure is put up after it.
 */
export async function settleBotRetire(
  retired: Promise<unknown>,
  setProblem: (problem: string | null) => void,
  readBots: () => void | Promise<void>,
): Promise<void> {
  let failure: unknown = null
  try {
    await retired
  } catch (error) {
    failure = error
  }
  await readBots()
  if (failure !== null) setProblem(String(failure))
}
