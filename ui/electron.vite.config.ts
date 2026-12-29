import { defineConfig } from 'electron-vite'
import react from '@vitejs/plugin-react'
import { copyFileSync, cpSync, createReadStream, existsSync, mkdirSync } from 'node:fs'
import { resolve, sep } from 'node:path'
import type { Plugin } from 'vite'

/**
 * Serve and ship Leo's SVG icons so `<leo-icon>` mask-images resolve under both
 * Vite's localhost in dev and `file://` in a packaged app. Icons stay in
 * `node_modules/@brave/nala/icons`; nothing is committed under `src/`.
 */
export function leoIcons(): Plugin {
  const source = resolve(__dirname, 'node_modules/@brave/nala/icons')

  return {
    name: 'leo-icons',
    configureServer(server) {
      server.middlewares.use('/nala-icons', (req, res, next) => {
        const name = (req.url ?? '').replace(/^\//, '').replace(/\?.*$/, '')
        if (!name || name.includes('..') || !name.endsWith('.svg')) {
          next()
          return
        }
        const file = resolve(source, name)
        if (!file.startsWith(source + sep) || !existsSync(file)) {
          next()
          return
        }
        res.setHeader('Content-Type', 'image/svg+xml')
        res.setHeader('Cache-Control', 'public, max-age=86400')
        createReadStream(file).pipe(res)
      })
    },
    writeBundle(options) {
      if (!options.dir || !existsSync(source)) return
      const dest = resolve(options.dir, 'nala-icons')
      mkdirSync(dest, { recursive: true })
      cpSync(source, dest, { recursive: true })
    },
  }
}

/**
 * Serve and ship the application's own icon, `build/icon.svg`, as `app-icon.svg` beside the page,
 * so the renderer names it with a plain relative URL. The file the app and installer icons are
 * rendered from stays the one copy; nothing is committed under `src/`, and nothing in the
 * renderer imports it, which keeps it out of the esbuild bundles the tests make.
 */
export function appIcon(): Plugin {
  const source = resolve(__dirname, 'build/icon.svg')

  return {
    name: 'app-icon',
    configureServer(server) {
      server.middlewares.use('/app-icon.svg', (_req, res) => {
        res.setHeader('Content-Type', 'image/svg+xml')
        createReadStream(source).pipe(res)
      })
    },
    writeBundle(options) {
      if (!options.dir) return
      copyFileSync(source, resolve(options.dir, 'app-icon.svg'))
    },
  }
}

/**
 * Ship the WebAssembly session client beside the main process's code, inside the app's archive.
 * The main process loads it by a path from `__dirname`, which names the same place in a build and in
 * a packaged app, so nothing is read from outside the archive. The module is built by
 * `ui/scripts/build-session-wasm.sh` (`pnpm run bridge`, `make session-wasm`) into
 * `dist/session-wasm`, and by the release's container for each platform. `BRAVEBOT_SESSION_WASM_DIR`
 * names another place, as a test does. A build with no module stops, rather than packaging an app
 * that cannot start its client.
 */
export function sessionWasm(): Plugin {
  const name = 'bravebot_session_wasm_bg.wasm'
  const directory = resolve(process.env.BRAVEBOT_SESSION_WASM_DIR || resolve(__dirname, '..', process.env.SESSION_WASM_OUT ?? 'dist/session-wasm'))

  return {
    name: 'session-wasm',
    buildStart() {
      if (!existsSync(resolve(directory, name))) {
        this.error(`the WebAssembly session client is not in ${directory}: run \`pnpm run bridge\` or \`make session-wasm\``)
      }
    },
    writeBundle(options) {
      if (!options.dir) return
      copyFileSync(resolve(directory, name), resolve(options.dir, name))
    },
  }
}

export default defineConfig({
  // The entry decides whether this is the ordinary app or the desktop as a client of the host, and
  // loads the ordinary app only for the first, so a host client runs none of its start-up work.
  // The chunks sit beside the entry, not in a folder of their own: the main process finds the
  // preloads and pages by `__dirname` and a path up from it.
  main: {
    plugins: [sessionWasm()],
    build: {
      rollupOptions: {
        input: { index: resolve(__dirname, 'src/main/entry.ts') },
        output: { chunkFileNames: '[name]-[hash].js' },
      },
    },
  },
  // Five preloads and five pages: the window somebody types in, the offscreen one a PDF is
  // printed from, the one a sign-in's URL or code is shown in, the one a key is typed in, and the
  // one the desktop shows as a client of the host.
  // Rollup names each chunk after its key, which is what puts them at the paths
  // `src/main/export.ts` loads them from.
  preload: {
    build: {
      rollupOptions: {
        input: {
          index: resolve(__dirname, 'src/preload/index.ts'),
          export: resolve(__dirname, 'src/preload/export.ts'),
          'sign-in': resolve(__dirname, 'src/preload/sign-in.ts'),
          'key-window': resolve(__dirname, 'src/preload/key-window.ts'),
          prototype: resolve(__dirname, 'src/preload/prototype.ts'),
        },
      },
    },
  },
  renderer: {
    root: resolve(__dirname, 'src/renderer'),
    build: {
      rollupOptions: {
        input: {
          index: resolve(__dirname, 'src/renderer/index.html'),
          export: resolve(__dirname, 'src/renderer/export.html'),
          'sign-in': resolve(__dirname, 'src/renderer/sign-in.html'),
          'key-window': resolve(__dirname, 'src/renderer/key-window.html'),
          prototype: resolve(__dirname, 'src/renderer/prototype.html'),
        },
      },
    },
    plugins: [react(), leoIcons(), appIcon()],
  },
})
