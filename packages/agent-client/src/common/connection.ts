/** Where the client writes. A transport adapter supplies it; throwing means the write failed. */
export interface LineSink {
  write(line: string): void
}

/** Deadlines for requests. The common code has no timers; the adapter supplies them. */
export interface Deadlines {
  ms: number
  /** Run `fire` after `ms`; the returned function cancels it. */
  schedule(ms: number, fire: () => void): () => void
}
