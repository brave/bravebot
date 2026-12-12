/**
 * The name of the channel the window's requests to the agent cross on.
 *
 * The preload invokes it and the main process registers the handler for it, so both import this
 * constant and a rename lands on both sides at once. The wire value is part of what the drivers
 * under `scripts/` replace by name, so it does not change.
 *
 * This module imports nothing. The preload is built as a sandboxed script that cannot load a
 * sibling file, and a module with no imports used by one preload entry is inlined into it.
 */
export const REQUEST_CHANNEL = 'bravebot:request'
