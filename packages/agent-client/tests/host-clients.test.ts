import assert from 'node:assert/strict'
import { execFileSync, spawn, type ChildProcessWithoutNullStreams } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { ModelStub, type PlannerStep } from './support/model-stub.js'
import { hostBinary, isolatedEnvironment } from './support/rig.js'
import { Typed } from './support/typed-client.js'
import { within } from './support/wait.js'

const here = dirname(fileURLToPath(import.meta.url))
const hostClient = join(here, '../scripts/host-client.js')

interface Options {
  /** What each client may answer. */
  answers: Record<string, string>
  plans: Record<string, PlannerStep[]>
  /** The host program, where it is not the built `bravebot-host`. */
  program?: string
  /** How long the host has to ask about its workspace, in milliseconds. */
  asksWithin?: number
}

/** Registers what stops a host, to run when the test that started it ends, passed or failed. */
type AtTheEnd = (stop: () => Promise<void>) => void

class Host {
  readonly waiters: (() => void)[] = []
  readonly stub!: ModelStub
  readonly project!: string
  private text = ''
  private child!: ChildProcessWithoutNullStreams
  private scratch!: string
  private exited!: Promise<void>
  private readonly clients: Typed[] = []

  static async start(options: Options, atTheEnd: AtTheEnd): Promise<Host> {
    const host = new Host()
    host.scratch = realpathSync(mkdtempSync(join(tmpdir(), 'host-clients-')))
    // Before anything is started, so a start that fails stops what it did start. The model service
    // alone keeps the test process from exiting.
    atTheEnd(() => host.stop())
    const project = join(host.scratch, 'project')
    const home = join(host.scratch, 'home')
    mkdirSync(project)
    mkdirSync(join(home, '.bravebot'), { recursive: true })
    const stub = await ModelStub.start(options.plans)
    Object.assign(host, { stub, project })
    const fifos = new Map<string, string>()
    const groups: string[] = []
    for (const [name, kinds] of Object.entries(options.answers)) {
      const fifo = join(host.scratch, `${name}.input`)
      // What it writes to its standard error is in the error thrown, and not on this process's own.
      execFileSync('mkfifo', [fifo], { stdio: 'pipe' })
      fifos.set(name, fifo)
      groups.push(
        '--client', name, '--answers', kinds, '--program', process.execPath,
        '--arg', hostClient, '--arg', '--name', '--arg', name, '--arg', '--workspace', '--arg', project, '--arg', '--input', '--arg', fifo,
      )
    }
    host.child = spawn(options.program ?? hostBinary(), ['--sessions-root', join(host.scratch, 'sessions'), '--workspace', project, ...groups], {
      env: isolatedEnvironment(home, stub.endpoint),
      cwd: host.scratch,
    })
    host.child.stderr.setEncoding('utf8')
    host.child.stderr.on('data', (chunk: string) => {
      host.text += chunk
      const woken = host.waiters.splice(0)
      for (const wake of woken) wake()
    })
    host.exited = new Promise<void>((resolve) => host.child.once('exit', () => resolve()))
    // A no to the question about the workspace, so each session asks its clients about trust.
    await within(
      new Promise<void>((resolve) => {
        const look = () => {
          if (host.text.includes('trust this directory? [y/N] ')) {
            host.child.stdin.write('n\n')
            return resolve()
          }
          host.waiters.push(look)
        }
        look()
      }),
      'the host to ask about its workspace',
      options.asksWithin,
    )
    for (const [name, fifo] of fifos) host.clients.push(new Typed(name, host, fifo))
    return host
  }

  /** Resolves once the host has said `text` on its standard error. */
  says(text: string): Promise<void> {
    return within(
      new Promise<void>((resolve) => {
        const look = () => (this.text.includes(text) ? resolve() : void this.waiters.push(look))
        look()
      }),
      `the host to say ${text}`,
    ).catch((error: unknown) => {
      // A line that never came is not the same fault as a host that said something else or that
      // exited, so the timeout carries what the host did say and whether it is still running.
      const { exitCode, signalCode } = this.child
      const state = exitCode === null && signalCode === null ? 'still running' : `exited with ${exitCode ?? signalCode}`
      const tail = this.text.split('\n').slice(-20).join('\n')
      const reason = error instanceof Error ? error.message : String(error)
      throw new Error(`${reason}; the host is ${state} and its last lines were:\n${tail}`)
    })
  }

  client(name: string): Typed {
    const found = this.clients.find((typed) => typed.name === name)
    assert.ok(found, `no client ${name}`)
    return found
  }

  /** What `name` said, one entry per line, without the prefix. */
  lines(name: string): string[] {
    const prefix = `host-client ${name}: `
    // The last segment is a line still being written, or empty.
    return this.text
      .split('\n')
      .slice(0, -1)
      .filter((line) => line.startsWith(prefix))
      .map((line) => line.slice(prefix.length))
  }

  async stop(): Promise<void> {
    for (const typed of this.clients) {
      try {
        typed.leave()
      } catch {
        // Closed already.
      }
    }
    // A start that failed may have no host process and no model service.
    if (this.child?.exitCode === null) {
      this.child.stdin.end('quit\n')
      await within(this.exited, 'the host to stop', 15_000).catch(() => this.child.kill('SIGKILL'))
    }
    await this.stub?.stop()
    rmSync(this.scratch, { recursive: true, force: true })
  }
}

const ALL = 'confirm,run,fetch,ask,trust'
const WITHOUT_TRUST = 'confirm,run,fetch,ask'
const WRITE: Record<string, PlannerStep[]> = {
  'plan:write': [{ tool: { name: 'write_file', arguments: { path: 'out.txt', contents: 'written after approval\n' } } }, { say: 'Wrote out.txt.' }],
  'plan:hold': [{ say: 'held and done', hold: 'turn' }],
}

/** The session id the client opened or joined, from its `session ID status S` line. */
const sessionOf = (line: string): string => /^session (\S+) status/.exec(line)![1]!

/** How many child processes and listening servers keep this process from exiting. */
const held = (): number => process.getActiveResourcesInfo().filter((kind) => kind === 'ProcessWrap' || kind === 'TCPServerWrap').length

/**
 * Resolves once this process holds no child process and no listening server. A handle stays listed
 * until the event loop has closed it, which no event announces, so this polls until a deadline.
 */
async function released(): Promise<void> {
  const deadline = Date.now() + 10_000
  while (held() > 0) {
    assert.ok(Date.now() < deadline, `a host or a model service outlived its test: ${process.getActiveResourcesInfo().join(', ')}`)
    await new Promise((resolve) => setTimeout(resolve, 10))
  }
}

/** The command line of each running process that names `directory`. The command line of `ps` does not name it. */
function naming(directory: string): string[] {
  const all = execFileSync('ps', ['-A', '-ww', '-o', 'args='], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
  return all.split('\n').filter((line) => line.includes(directory))
}

/** Runs each registered stop once. A test registers this for its end, so a test that fails before it stops its host still stops it. */
async function run(ends: (() => Promise<void>)[]): Promise<void> {
  for (const stop of ends.splice(0)) await stop()
}

/**
 * A test that fails while its host starts has no host to stop by hand, and the test process does
 * not exit while it holds the host's process or the model service's port, so `make check-agent-client`
 * would not return.
 */
test('a host that never asks about its workspace is stopped with its model service when its test ends', async (t) => {
  const scratch = mkdtempSync(join(tmpdir(), 'host-clients-silent-'))
  const ends: (() => Promise<void>)[] = []
  t.after(() => run(ends))
  try {
    const silent = join(scratch, 'silent-host')
    // Asks nothing, and ends when it is typed a line or its input ends.
    writeFileSync(silent, '#!/bin/sh\nread line\n')
    chmodSync(silent, 0o755)
    await released()
    await assert.rejects(
      Host.start({ answers: { desk: ALL }, plans: WRITE, program: silent, asksWithin: 100 }, (stop) => void ends.push(stop)),
      /waiting for the host to ask about its workspace/,
    )
    assert.equal(ends.length, 1, 'the failed start registered nothing to stop its host')
    assert.equal(held(), 2, 'the failed start left no host and model service to stop, so this test shows nothing')
    await run(ends)
    await released()
  } finally {
    rmSync(scratch, { recursive: true, force: true })
  }
})

/** A start that fails before its host runs has a model service listening, and the test process does not exit while it listens. */
test('a start that fails before its host runs has its model service stopped when its test ends', async (t) => {
  const ends: (() => Promise<void>)[] = []
  t.after(() => run(ends))
  await released()
  // No pipe can be made for this name, since its directory does not exist.
  await assert.rejects(Host.start({ answers: { 'absent/desk': ALL }, plans: WRITE }, (stop) => void ends.push(stop)), /mkfifo/)
  assert.equal(ends.length, 1, 'the failed start registered nothing to stop its model service')
  assert.equal(held(), 1, 'the failed start left no model service to stop, so this test shows nothing')
  await run(ends)
  await released()
})

/** A test that fails after its host started leaves the host and both clients running unless its own end stops them. */
test('a host and the clients it started are gone once what its test registered has run', async (t) => {
  const ends: (() => Promise<void>)[] = []
  t.after(() => run(ends))
  await released()
  const host = await Host.start({ answers: { desk: ALL, phone: ALL }, plans: WRITE }, (stop) => void ends.push(stop))
  const scratch = dirname(host.project)
  host.client('desk').type('list')
  host.client('phone').type('list')
  await host.client('desk').next(/^answers /)
  await host.client('phone').next(/^answers /)
  // The host's command line names the client script too, as an argument, so a client is a line that starts with the Node path and then the script.
  const clients = naming(scratch).filter((line) => line.startsWith(`${process.execPath} ${hostClient} `))
  assert.equal(clients.length, 2, 'the two clients were not running before the end')
  await run(ends)
  assert.deepEqual(naming(scratch), [], 'a host or a client outlived its test')
  await released()
  assert.ok(!existsSync(scratch), 'the scratch directory outlived its test')
})

test('trust is answered by the client that may, and the client that may not is not asked and is refused', async (t) => {
  const host = await Host.start({ answers: { desk: ALL, phone: WITHOUT_TRUST }, plans: WRITE }, (stop) => t.after(stop))
  const desk = host.client('desk')
  const phone = host.client('phone')

  desk.type('new')
  const opened = await desk.next(/^session \S+ status awaiting_trust/)
  const session = sessionOf(opened)
  await desk.next(/^trust question: /)

  phone.type(`attach ${session}`)
  await phone.next(/^session \S+ status awaiting_trust/)
  phone.type('trust yes')
  await phone.next(/^failed: .*not_allowed/)
  assert.deepEqual(phone.said(/^trust question/), [], 'the client that may not answer trust was asked')
  assert.deepEqual(desk.said(/^trust answered/), [], 'the refusal of the phone answered the question')

  desk.type('no')
  await desk.next(/^trust answered no/)
  await phone.next(/^view \d+ turn 0 status idle actor desk/)
})

test('a question is shown to both clients, the first answer lands, and a later answer from the other client is refused with the file showing the first answer only', async (t) => {
  const host = await Host.start({ answers: { desk: ALL, phone: ALL }, plans: WRITE }, (stop) => t.after(stop))
  const desk = host.client('desk')
  const phone = host.client('phone')

  desk.type('new')
  const session = sessionOf(await desk.next(/^session \S+ status awaiting_trust/))
  await desk.next(/^trust question: /)
  desk.type('no')
  await desk.next(/^trust answered no/)
  phone.type(`attach ${session}`)
  await phone.next(/^session \S+ status idle/)

  desk.type('send plan:write')
  const asked = await desk.next(/^question confirm \d+:/)
  await phone.next(/^question confirm \d+:/)
  const request = /^question confirm (\d+):/.exec(asked)![1]!
  assert.ok(!existsSync(join(host.project, 'out.txt')))
  phone.type('approve')
  await phone.next(/^approve request/)
  // Refused either by the desk's client, whose view may already show the question resolved, or by
  // the host as `no_such_request`. The host's refusal of a second answer is checked in its process
  // tests.
  desk.type(`decide ${request} reject`)
  await desk.next(/^failed: /)
  // The view that ends the turn may be said before or after the line about a refused answer.
  await desk.reached(/status completed actor phone/)
  assert.equal(readFileSync(join(host.project, 'out.txt'), 'utf8'), 'written after approval\n')
  // Each client's view names the client that acted last, the phone for the answer.
  await phone.reached(/status completed actor phone/)
})

test('a client leaving keeps the question for the one that stays, and a question the other cannot answer is shown as one to answer elsewhere', async (t) => {
  const host = await Host.start({ answers: { desk: ALL, phone: 'run' }, plans: WRITE }, (stop) => t.after(stop))
  const desk = host.client('desk')
  const phone = host.client('phone')

  desk.type('new')
  const session = sessionOf(await desk.next(/^session \S+ status awaiting_trust/))
  await desk.next(/^trust question: /)
  desk.type('no')
  await desk.next(/^trust answered no/)
  phone.type(`attach ${session}`)
  await phone.next(/^session \S+ status idle/)

  desk.type('send plan:write')
  const asked = await desk.next(/^question confirm \d+:/)
  // The phone may answer runs and not writes, so it is told to answer on another device.
  await phone.next(/^answer on another device: a confirm question/)
  phone.type('quit')
  await phone.next(/^ending/)
  // The host narrows who can answer when it sees the phone's channel end, not when the phone says so.
  await host.says('bravebot-host: client phone ended')
  const request = /^question confirm (\d+):/.exec(asked)![1]!
  assert.ok(request.length > 0)
  desk.type('approve')
  await desk.next(/^approve request/)
  // The view that ends the turn may be said before or after the line about the answer.
  await desk.reached(/status completed actor desk/)
  assert.equal(readFileSync(join(host.project, 'out.txt'), 'utf8'), 'written after approval\n')
})

test('a send from the second client while a turn runs is refused as busy, and the first turn ends', async (t) => {
  const host = await Host.start({ answers: { desk: ALL, phone: ALL }, plans: WRITE }, (stop) => t.after(stop))
  const desk = host.client('desk')
  const phone = host.client('phone')

  desk.type('new')
  const session = sessionOf(await desk.next(/^session \S+ status awaiting_trust/))
  await desk.next(/^trust question: /)
  desk.type('no')
  await desk.next(/^trust answered no/)
  phone.type(`attach ${session}`)
  await phone.next(/^session \S+ status idle/)

  desk.type('send plan:hold')
  await host.stub.reached('turn')
  phone.type('send plan:hold again')
  await phone.next(/^failed: .*turn_in_flight/)
  host.stub.release('turn')
  await phone.next(/status completed actor desk/)
  assert.equal(host.stub.requests.length, 1, 'the refused send reached the model')
})
