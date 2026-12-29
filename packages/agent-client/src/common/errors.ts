/**
 * A request that failed. `outcome` says what the caller may conclude: `rejected` means the request
 * was refused and had no effect; `unknown` means it may have reached the bridge and taken effect, so
 * the caller must look at the current state before trying again.
 */
export class RpcError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly outcome: 'rejected' | 'unknown',
    /** Why the host refused, in the word it gives for a client to read, where it gives one: `past_ceiling` or `one_turn_grant`. */
    readonly reason?: string,
  ) {
    super(message)
    this.name = 'RpcError'
  }
}

/**
 * The host refused to let this connection join a session, for a reason the person can end or wait
 * out: `reason` is `past_ceiling` where the session reaches past what this phone or window was
 * approved for, until the person approves it on the host, and `one_turn_grant` where a grant for
 * one turn keeps it out while the grant holds. Nothing is retried.
 */
export class JoinRefusedError extends RpcError {
  constructor(message: string, reason: string) {
    super('not_allowed', message, 'rejected', reason)
    this.name = 'JoinRefusedError'
  }
}

/** The runtime lacks the session view this client requires, or advertises a version it does not know. */
export class CapabilityError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'CapabilityError'
  }
}

/** The peer sent something the wire contract does not allow. */
export class ProtocolError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'ProtocolError'
  }
}

/** The client refused an operation locally, without sending it. */
export class UnsupportedError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'UnsupportedError'
  }
}

/** The connection ended. Requests in flight fail with this; nothing is retried. */
export class ConnectionLostError extends RpcError {
  constructor(detail: string) {
    super('agent_gone', detail, 'unknown')
    this.name = 'ConnectionLostError'
  }
}

/**
 * A send that may have reached the bridge. Look `messageId` up with `messageStatus` before sending
 * it again; nothing is resent on the caller's behalf.
 */
export class UnknownSendError extends RpcError {
  constructor(
    readonly messageId: string,
    cause: RpcError,
  ) {
    super(cause.code, cause.message, 'unknown')
    this.name = 'UnknownSendError'
  }
}
