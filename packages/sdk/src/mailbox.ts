interface Waiter<T> {
  resolve(result: IteratorResult<T, undefined>): void
  reject(error: Error): void
}

/** A queue read by one consumer: items arrive in order, then the queue ends or fails. */
export class Mailbox<T> {
  private readonly items: T[] = []
  private readonly waiting: Waiter<T>[] = []
  private ended = false
  private failure: Error | undefined

  push(item: T): void {
    if (this.ended) return
    const waiter = this.waiting.shift()
    if (waiter) waiter.resolve({ value: item, done: false })
    else this.items.push(item)
  }

  end(): void {
    if (this.ended) return
    this.ended = true
    for (const waiter of this.waiting.splice(0)) waiter.resolve({ value: undefined, done: true })
  }

  /** Ends the queue with an error, which is reported once the items already queued have been read. */
  fail(error: Error): void {
    if (this.ended) return
    this.ended = true
    this.failure = error
    for (const waiter of this.waiting.splice(0)) waiter.reject(error)
  }

  next(): Promise<IteratorResult<T, undefined>> {
    return this.take().result
  }

  /**
   * Like `next`, and `cancel` withdraws the wait if nothing has settled it yet, so an item that
   * arrives later goes to the next reader and not to this one.
   */
  take(): { result: Promise<IteratorResult<T, undefined>>; cancel(): void } {
    if (this.items.length > 0) return { result: Promise.resolve({ value: this.items.shift() as T, done: false }), cancel: () => undefined }
    return this.takeNext()
  }

  /**
   * Like `take`, but never gives an item that was queued before the call: the wait is for the next
   * item to arrive, and the items already queued stay for `next`. A failure or an end is reported at
   * once, since nothing more will arrive.
   *
   * `cancel` withdraws the wait. An item the wait had already been given goes back to the front of
   * the queue, or to the next waiting reader, so a wait that is abandoned consumes nothing. A second
   * `cancel` does nothing.
   */
  takeNext(): { result: Promise<IteratorResult<T, undefined>>; cancel(): void } {
    if (this.failure) return { result: Promise.reject(this.failure), cancel: () => undefined }
    if (this.ended) return { result: Promise.resolve({ value: undefined, done: true }), cancel: () => undefined }
    let waiter: Waiter<T> | undefined
    let given: IteratorResult<T, undefined> | undefined
    let cancelled = false
    const result = new Promise<IteratorResult<T, undefined>>((resolve, reject) => {
      waiter = {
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
        if (cancelled) return
        cancelled = true
        const at = waiter === undefined ? -1 : this.waiting.indexOf(waiter)
        if (at >= 0) this.waiting.splice(at, 1)
        else if (given && !given.done) this.restore(given.value)
      },
    }
  }

  /** Puts an item that was given to a reader that did not keep it back in front of the queue. */
  private restore(item: T): void {
    const waiter = this.waiting.shift()
    if (waiter) waiter.resolve({ value: item, done: false })
    else this.items.unshift(item)
  }
}
