/** A promise that rejects after `ms`, so a test that never reaches its state fails instead of hanging. */
export function within<T>(promise: Promise<T>, what: string, ms = 30_000): Promise<T> {
  let timer: NodeJS.Timeout | undefined
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error(`timed out after ${ms}ms waiting for ${what}`)), ms)
  })
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer))
}

/** Resolves once no process has the id `pid`, and rejects after the deadline if one still has. */
export function processGone(pid: number, what: string, ms = 10_000): Promise<void> {
  const check = async (): Promise<void> => {
    for (;;) {
      try {
        process.kill(pid, 0)
      } catch {
        return
      }
      await new Promise((resolve) => setTimeout(resolve, 20))
    }
  }
  return within(check(), what, ms)
}
