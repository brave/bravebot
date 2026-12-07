// Prints the path of the `bravebot` that `cargo build -p bravebot-cli --bin bravebot` writes, in the
// target directory Cargo is configured to use (CARGO_TARGET_DIR, build.target-dir or the default).
// `make check-sdk` hands it to the tests as BRAVEBOT_BIN, so they run the binary that was just
// built and not one found at a default path.
import { execFileSync } from 'node:child_process'
import { join } from 'node:path'

const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 }))
process.stdout.write(`${join(metadata.target_directory, 'debug', process.platform === 'win32' ? 'bravebot.exe' : 'bravebot')}\n`)
