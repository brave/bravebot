/** A promise that rejects after `ms`, so a test that never reaches its state fails instead of hanging. */
export function within<T>(promise: Promise<T>, what: string, ms = 30_000): Promise<T> {
  let timer: NodeJS.Timeout | undefined
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error(`timed out after ${ms}ms waiting for ${what}`)), ms)
  })
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer))
}

/** Resolves once no process has the id `pid`, and rejects after the deadline if one still has. */
export async function processGone(pid: number, what: string, ms = 10_000): Promise<void> {
  // The deadline is checked inside the loop, so a process that stays alive leaves no timer behind
  // once the wait has rejected.
  const deadline = Date.now() + ms
  for (;;) {
    try {
      process.kill(pid, 0)
    } catch {
      return
    }
    if (Date.now() >= deadline) throw new Error(`timed out after ${ms}ms waiting for ${what}`)
    await new Promise((resolve) => setTimeout(resolve, 20))
  }
}
