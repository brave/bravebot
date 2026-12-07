import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const FIXTURE = join(here, '../../../test-fixtures/fake-bravebot.mjs')

export interface Fake {
  /** An executable that runs the stand-in in `scenario`. */
  command: string
  env: NodeJS.ProcessEnv
  argv(): string[]
  stdin(): string[]
  /** The process id the stand-in recorded, once it has started. */
  pid(): number | undefined
  dispose(): void
}

/** A stand-in for the `bravebot` command that writes what `scenario` says (see test-fixtures/fake-bravebot.mjs). */
export function fake(scenario: string): Fake {
  const scratch = realpathSync(mkdtempSync(join(tmpdir(), 'sdk-fake-')))
  mkdirSync(scratch, { recursive: true })
  const command = join(scratch, 'bravebot')
  // The Node executable and the fixture are read from the environment as data, so a character in a
  // checkout path that a shell expands inside double quotes is not read as shell syntax.
  writeFileSync(command, '#!/bin/sh\nexec "$FAKE_NODE" "$FAKE_FIXTURE" "$@"\n', { mode: 0o755 })
  const argvFile = join(scratch, 'argv.json')
  const stdinFile = join(scratch, 'stdin.txt')
  const pidFile = join(scratch, 'pid.txt')
  const pidOf = (): number | undefined => {
    try {
      const pid = Number(readFileSync(pidFile, 'utf8'))
      return Number.isInteger(pid) && pid > 0 ? pid : undefined
    } catch {
      return undefined
    }
  }
  return {
    command,
    env: {
      PATH: process.env.PATH,
      FAKE_NODE: process.execPath,
      FAKE_FIXTURE: FIXTURE,
      FAKE_SCENARIO: scenario,
      FAKE_ARGV_FILE: argvFile,
      FAKE_STDIN_FILE: stdinFile,
      FAKE_PID_FILE: pidFile,
    },
    pid: pidOf,
    argv: () => JSON.parse(readFileSync(argvFile, 'utf8')) as string[],
    stdin: () => {
      try {
        return readFileSync(stdinFile, 'utf8').split('\n').filter((line) => line !== '')
      } catch {
        return []
      }
    },
    dispose: () => {
      // A stand-in a failed assertion left running is stopped here, so it cannot hold the test worker open.
      const left = pidOf()
      if (left !== undefined) {
        try {
          process.kill(left, 'SIGKILL')
        } catch {
          // It already ended.
        }
      }
      rmSync(scratch, { recursive: true, force: true })
    },
  }
}
