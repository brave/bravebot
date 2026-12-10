interface Waiter<T> {
  /** Whether the item it is given stays reserved until `commit` or `cancel` (see `takeNext`). */
  readonly reserving: boolean
  resolve(result: IteratorResult<T, undefined>): void
  reject(error: Error): void
}

/** A wait for an item: `result` settles with it, and `cancel` and `commit` release a reservation. */
export interface Take<T> {
  result: Promise<IteratorResult<T, undefined>>
  /** Withdraws the wait, and puts an item the wait was given back where it was. A second call, or a call after `commit`, does nothing. */
  cancel(): void
  /** Keeps the item the wait was given, and lets the items that arrived meanwhile go to their readers. */
  commit(): void
}

/** A queue read by one consumer: items arrive in order, then the queue ends or fails. */
export class Mailbox<T> {
  /** Items nobody has asked for yet. */
  private readonly items: T[] = []
  /** Items that arrived and are not yet given to a reader, in arrival order. */
  private readonly queue: T[] = []
  private readonly waiting: Waiter<T>[] = []
  private ended = false
  private failure: Error | undefined
  /** An item was given to a reserving wait that has not committed or been cancelled. */
  private held = false

  push(item: T): void {
    if (this.ended) return
    this.queue.push(item)
    this.flush()
  }

  end(): void {
    if (this.ended) return
    this.ended = true
    this.flush()
  }

  /** Ends the queue with an error, which is reported once the items already queued have been read. */
  fail(error: Error): void {
    if (this.ended) return
    this.ended = true
    this.failure = error
    this.flush()
  }

  /**
   * Gives each arrived item to the oldest waiting reader, or keeps it for `next`. Nothing is given
   * while an item is reserved: a later item must not reach a reader before the reserved one, which
   * goes back to the front if its wait is cancelled. The end or the failure is reported once nothing
   * is reserved or waiting to be given.
   */
  private flush(): void {
    while (!this.held && this.queue.length > 0) {
      const item = this.queue.shift() as T
      const waiter = this.waiting.shift()
      if (waiter) {
        if (waiter.reserving) this.held = true
        waiter.resolve({ value: item, done: false })
      } else this.items.push(item)
    }
    if (this.ended && !this.held && this.queue.length === 0) {
      for (const waiter of this.waiting.splice(0)) {
        if (this.failure) waiter.reject(this.failure)
        else waiter.resolve({ value: undefined, done: true })
      }
    }
  }

  next(): Promise<IteratorResult<T, undefined>> {
    if (this.items.length > 0) return Promise.resolve({ value: this.items.shift() as T, done: false })
    return this.wait(false).result
  }

  /**
   * Waits for the next item to arrive and never gives an item that was queued before the call, which
   * stays for `next`. A failure or an end is reported at once, since nothing more will arrive.
   *
   * An item the wait is given is reserved: later items wait behind it until `commit` keeps it or
   * `cancel` puts it back at the front, so a reader never gets a later item before an earlier one
   * that a refused wait returned.
   */
  takeNext(): Take<T> {
    return this.wait(true)
  }

  private wait(reserving: boolean): Take<T> {
    const nothing = (): void => undefined
    if (this.ended && !this.held && this.queue.length === 0) {
      const result = this.failure ? Promise.reject(this.failure) : Promise.resolve<IteratorResult<T, undefined>>({ value: undefined, done: true })
      return { result, cancel: nothing, commit: nothing }
    }
    let waiter: Waiter<T> | undefined
    let given: IteratorResult<T, undefined> | undefined
    let finished = false
    const result = new Promise<IteratorResult<T, undefined>>((resolve, reject) => {
      waiter = {
        reserving,
        resolve: (step) => {
          given = step
          resolve(step)
        },
        reject,
      }
      this.waiting.push(waiter)
    })
    return {
      result,
      cancel: () => {
        if (finished) return
        finished = true
        const at = waiter === undefined ? -1 : this.waiting.indexOf(waiter)
        if (at >= 0) this.waiting.splice(at, 1)
        else if (reserving && given && !given.done) {
          this.held = false
          this.queue.unshift(given.value)
          this.flush()
        }
      },
      commit: () => {
        if (finished) return
        finished = true
        if (reserving && given && !given.done) {
          this.held = false
          this.flush()
        }
      },
    }
  }
}
