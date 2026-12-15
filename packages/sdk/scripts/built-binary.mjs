// Prints the path of the `bravebot` that `cargo build -p bravebot-cli --bin bravebot` writes. The path
// is the `executable` of the build's own `compiler-artifact` message, so it holds for whatever
// target directory and explicit build target Cargo is configured with (CARGO_TARGET_DIR,
// build.target-dir, build.target or the default). `make check-sdk` builds first, so this build has
// nothing left to compile. It hands the path to the tests as BRAVEBOT_BIN, so they run the binary
// that was just built and not one found at a default path.
import { execFileSync } from 'node:child_process'

const output = execFileSync('cargo', ['build', '-p', 'bravebot-cli', '--bin', 'bravebot', '--message-format=json-render-diagnostics'], {
  encoding: 'utf8',
  env: { ...process.env, BRAVEBOT_ALLOW_UNCONFIGURED_BUILD: '1' },
  maxBuffer: 256 * 1024 * 1024,
  stdio: ['ignore', 'pipe', 'inherit'],
})

let executable
for (const line of output.split('\n')) {
  if (!line.startsWith('{')) continue
  const message = JSON.parse(line)
  if (message.reason === 'compiler-artifact' && message.target?.name === 'bravebot' && message.target.kind?.includes('bin') && message.executable) {
    executable = message.executable
  }
}
if (!executable) {
  process.stderr.write('cargo did not report an executable for the bravebot binary\n')
  process.exit(1)
}
process.stdout.write(`${executable}\n`)
