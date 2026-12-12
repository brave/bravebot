// Pressing the controls of window components in a test that has no DOM.
//
// `loadHooked` bundles window code with a `react` whose hooks keep their state here, and `mount`
// draws a component tree the way React would: a component named in `expand` is called with its own
// hooks and replaced by what it returns, a state change draws the tree again at once, and effects
// run after each draw. Everything else (a Leo control, an element a test names nowhere) stays as the
// element it is, so a test finds a control by its `data-test` and calls its `onClick` or `onChange`.

import { build } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)

/** `react` with every hook this support keeps, and the rest of React as it is. */
const hooked = {
  name: 'hooked-react',
  setup(built) {
    built.onResolve({ filter: /^react$/ }, () => ({ path: 'react', namespace: 'hooked-react' }))
    built.onResolve({ filter: /^react-actual$/ }, () => ({ path: 'react', external: true }))
    built.onLoad({ filter: /.*/, namespace: 'hooked-react' }, () => ({
      loader: 'js',
      contents: `import * as actual from 'react-actual'
        export * from 'react-actual'
        export default actual.default ?? actual
        const hooks = () => globalThis.__hookedReact
        export const useState = (initial) => hooks().useState(initial)
        export const useId = () => hooks().useId()
        export const useRef = (initial) => hooks().useRef(initial)
        export const useMemo = (make, deps) => hooks().useMemo(make, deps)
        export const useCallback = (fn, deps) => hooks().useCallback(fn, deps)
        export const useEffect = (fn, deps) => hooks().useEffect(fn, deps)
        export const useLayoutEffect = (fn, deps) => hooks().useEffect(fn, deps)`,
    }))
  },
}

/** Window components from one entry file or from `stdin` source, with their hooks kept by `mount`. */
export async function loadHooked(entry, plugins = []) {
  const built = await build({
    ...(typeof entry === 'string' ? { entryPoints: [entry] } : { stdin: { loader: 'tsx', ...entry, resolveDir: process.cwd() } }),
    bundle: true, write: false, platform: 'node', format: 'cjs', jsx: 'automatic',
    external: ['react-dom', 'react/jsx-runtime'],
    plugins: [hooked, ...plugins],
  })
  const module = { exports: {} }
  new Function('require', 'module', 'exports', built.outputFiles[0].text)(require, module, module.exports)
  return module.exports
}

const same = (before, after) => before && after && before.length === after.length && before.every((value, at) => Object.is(value, after[at]))

/**
 * Draw `render()` and keep drawing it as state changes. `expand` says which components to call:
 * their `name`s, or a function of the component.
 *
 * With `strict`, a state updater function is called twice for each change, as React's StrictMode
 * does in development, and the second result is kept. An updater that sends a request or starts
 * any other effect runs it twice there, so a test that mounts the window the way `main.tsx` does
 * sets it.
 */
export function mount(render, expand, { strict = false } = {}) {
  const expands = typeof expand === 'function' ? expand : (type) => expand.includes(type.name)
  const fibers = new Map()
  let tree = null
  let drawing = false
  let drawAgain = false
  let effects = []
  let touched = new Set()

  function hooksOf(fiber) {
    const slot = () => (fiber.slots[fiber.at++] ??= {})
    return {
      useState(initial) {
        const mine = slot()
        if (!('value' in mine)) {
          mine.value = typeof initial === 'function' ? initial() : initial
          mine.set = (next) => {
            if (typeof next === 'function') {
              if (strict) next(mine.value)
              mine.value = next(mine.value)
            } else mine.value = next
            draw()
          }
        }
        return [mine.value, mine.set]
      },
      useId() { return `:hooked${fiber.at++}:` },
      useRef(initial) {
        const mine = slot()
        if (!('value' in mine)) mine.value = { current: initial }
        return mine.value
      },
      useMemo(make, deps) {
        const mine = slot()
        if (!same(mine.deps, deps)) { mine.value = make(); mine.deps = deps }
        return mine.value
      },
      useCallback(fn, deps) {
        const mine = slot()
        if (!same(mine.deps, deps)) { mine.value = fn; mine.deps = deps }
        return mine.value
      },
      useEffect(fn, deps) {
        const mine = slot()
        if (mine.deps && same(mine.deps, deps)) return
        mine.deps = deps
        effects.push(() => {
          mine.cleanup?.()
          mine.cleanup = fn()
        })
      },
    }
  }

  function call(path, type, props) {
    let fiber = fibers.get(path)
    if (!fiber) fibers.set(path, fiber = { slots: [], at: 0 })
    touched.add(path)
    fiber.at = 0
    globalThis.__hookedReact = hooksOf(fiber)
    try { return type(props) } finally { globalThis.__hookedReact = null }
  }

  function expandNode(node, path) {
    if (Array.isArray(node)) return node.map((each, at) => expandNode(each, `${path}.${at}`))
    if (!node || typeof node !== 'object' || !('props' in node)) return node
    if (typeof node.type === 'function' && expands(node.type)) {
      const here = `${path}/${node.type.name}${node.key ?? ''}`
      return expandNode(call(here, node.type, node.props), here)
    }
    if (node.props.children === undefined) return node
    return { ...node, props: { ...node.props, children: expandNode(node.props.children, `${path}/${typeof node.type === 'string' ? node.type : node.type?.name ?? 'node'}`) } }
  }

  function draw() {
    if (drawing) { drawAgain = true; return }
    drawing = true
    try {
      do {
        drawAgain = false
        touched = new Set()
        tree = expandNode(render(), '')
        // A component the tree no longer draws is gone, with its state, as it is in React.
        for (const [path, fiber] of fibers) {
          if (touched.has(path)) continue
          for (const slot of fiber.slots) slot.cleanup?.()
          fibers.delete(path)
        }
        const run = effects
        effects = []
        for (const effect of run) effect()
      } while (drawAgain)
    } finally { drawing = false }
  }
  draw()

  function* elements(node) {
    if (Array.isArray(node)) { for (const each of node) yield* elements(each); return }
    if (!node || typeof node !== 'object' || !('props' in node)) return
    yield node
    yield* elements(node.props.children)
  }

  /** `name` is a `data-test` value, or a class written `.name`. */
  const named = (name) => (each) => (name.startsWith('.')
    ? String(each.props.className ?? '').split(' ').includes(name.slice(1))
    : each.props['data-test'] === name)

  return {
    /** The element named `name`, or `undefined` where the tree draws none. */
    find: (name) => [...elements(tree)].find(named(name)),
    /** The text inside the element named `name`, or `null` where the tree draws none. */
    text(name) {
      const found = [...elements(tree)].find(named(name))
      if (!found) return null
      const words = (node) => (Array.isArray(node) ? node.map(words).join('') : typeof node === 'string' || typeof node === 'number' ? String(node) : node && typeof node === 'object' && 'props' in node ? words(node.props.children) : '')
      return words(found.props.children)
    },
  }
}

/**
 * Wait until `condition()` is truthy and return what it returned. The condition is first read after
 * one timer turn, so the promise callbacks a handler started have run, and is read again each turn
 * until `timeout` milliseconds have passed. Past that it throws, naming `what` is missing, so a
 * broken implementation fails with the effect that did not happen rather than at a later assertion.
 */
export async function until(condition, what, timeout = 2000) {
  const deadline = Date.now() + timeout
  for (;;) {
    await new Promise((resolve) => setTimeout(resolve, 1))
    const found = condition()
    if (found) return found
    if (Date.now() >= deadline) throw new Error(`timed out after ${timeout} ms waiting for ${what}`)
  }
}
