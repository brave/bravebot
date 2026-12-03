# Developing on Windows

Windows is a platform bravebot ships for, and you develop it natively: Git Bash for the shell and
the `x86_64-pc-windows-gnu` Rust toolchain for the build. CI's Windows jobs use both, so a result
you get here is the one CI gets. You do not need WSL, which is an optional Windows feature that
managed machines often lack.

Run every `make` command from **Git Bash**, not PowerShell or cmd. The Makefile's recipes are
written for a POSIX shell and for `sed`, `grep`, `cp`, `tr` and `sort`, which Git Bash provides.

Follow the steps in order. Every command is written out in full; paste it as it is.

## 1. Install the programs

Open **PowerShell** from the Start menu (it does not need to be an administrator) and paste this
whole block. It installs Git for Windows, Python 3, Rustup, GNU make, MSYS2, Node.js and direnv:

```powershell
winget install -e --id Git.Git
winget install -e --id Python.Python.3.12
winget install -e --id Rustlang.Rustup
winget install -e --id ezwinports.make
winget install -e --id MSYS2.MSYS2
winget install -e --id OpenJS.NodeJS.LTS
winget install -e --id direnv.direnv
```

What they are for:

| Program | Why |
|---|---|
| Git for Windows | `git`, and **Git Bash**, which supplies `sh`, `sed`, `grep` and the other tools the Makefile uses |
| Python 3 | the checks and `make init` are Python scripts |
| Rustup | the Rust toolchain manager |
| ezwinports make | GNU make, which Windows does not ship |
| MSYS2 | the MinGW-w64 `gcc` that the `-gnu` Rust toolchain links with |
| Node.js LTS | the desktop application in `ui/`, the documentation site and the npm tests; bravebot needs 22.12 or later |
| direnv | loads the build configuration in `.envrc` (step 4) |

## 2. Install the linker

Still in PowerShell, install the compiler the Rust toolchain links with:

```powershell
C:\msys64\usr\bin\bash.exe -lc "pacman -S --needed --noconfirm mingw-w64-x86_64-gcc"
```

Then put it on your user `PATH`:

```powershell
[Environment]::SetEnvironmentVariable('Path', [Environment]::GetEnvironmentVariable('Path', 'User') + ';C:\msys64\mingw64\bin', 'User')
```

Run that second line **once**. Running it twice adds the folder twice, which is harmless but untidy.

Close PowerShell. Every window you open from now on sees the new programs.

## 3. Configure

### Turn off the Microsoft Store Python aliases

Windows ships fake `python.exe` and `python3.exe` that open the Microsoft Store and shadow a real
install. There is no command for this. Open Settings, then Apps, then Advanced app settings, then
App execution aliases, and switch **off** both `python.exe` and `python3.exe`.

### Set up Git, Rust and Python

Open **Git Bash** from the Start menu and paste this block. It stops git from converting line
endings (a checkout converted to CRLF breaks the shell scripts), installs the toolchain that ships,
and makes a `python3` command:

```sh
git config --global core.autocrlf input
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
rustup component add clippy rustfmt
cp "$(command -v python)" "$(dirname "$(command -v python)")/python3.exe"
corepack enable
```

Notes on those lines:

- The toolchain is `-gnu` because that is the Windows target that ships. Rustup's own default on
  Windows is `-msvc`, which is not.
- The `cp` line copies the Python interpreter to the name `python3`. The Makefile and the
  repository's scripts run `python3`, and Windows installs Python as `python`. It is a copy and not
  a shell script because the Python scripts start `python3` themselves and Windows cannot start a
  shell script that way. Run it again after you upgrade Python.
- `corepack enable` is for `ui/` and the documentation site only. If it says permission denied,
  open Git Bash as an administrator and run it there once.

Optional: `make test` uses `cargo-nextest` when it is installed and `cargo test` otherwise. To
install it:

```sh
cargo install cargo-nextest --locked
```

Close Git Bash and open a new one.

## 4. Clone, and choose a build configuration

```sh
git clone https://github.com/brave/bravebot.git
cd bravebot
```

A build with no configuration **fails** ([configuration.md](configuration.md) has the detail), so
pick one of the two.

**If you have Brave's backend credentials**, copy the template and edit it. `.envrc` is gitignored
and holds a signing key, so never commit it. The dev backend resolves only on the VPN.

```sh
cp contrib/envrc.example .envrc
echo 'eval "$(direnv hook bash)"' >> ~/.bashrc
```

Fill in the `replace-me` values in `.envrc`, close Git Bash, open a new one, and run:

```sh
cd bravebot
direnv allow
```

**If you do not**, build without credentials and supply them when you run bravebot:

```sh
echo 'export BRAVEBOT_ALLOW_UNCONFIGURED_BUILD=1' >> ~/.bashrc
```

Close Git Bash and open a new one.

## 5. Check the setup

In a new Git Bash window, confirm each tool is found:

```sh
make --version
python3 --version
cargo --version
rustup show active-toolchain
```

`make --version` must say GNU Make 4 or later, and the last line must say
`stable-x86_64-pc-windows-gnu`.

Then, from the repository root:

```sh
make init
make build
make test
```

`make init` links the checked-in agent configuration into the places each tool reads, and installs
the git hooks. On Windows it copies where Linux and macOS link, because creating symlinks there
needs elevated rights. Run it again after a definition under `agents/agents/` changes.

Before you push, run the check CI enforces: formatting, clippy with warnings as errors, the tests
and the toolchain's age.

```sh
make check
```

## 6. Everyday development

Use **Windows Terminal** with its **Git Bash** profile for all of this, and keep the editor of your
choice (VS Code with the rust-analyzer extension works well) open on the clone. Windows Terminal
gives programs a real console, which `make implement-issues` needs (see below). Git Bash's own
window (mintty) does not, and a program started there from native Windows Python sees no terminal.

Install Windows Terminal and VS Code once, from PowerShell:

```powershell
winget install -e --id Microsoft.WindowsTerminal
winget install -e --id Microsoft.VisualStudioCode
code --install-extension rust-lang.rust-analyzer
```

Add the Git Bash profile once. In Windows Terminal open Settings, Add a new profile, New empty
profile, and set:

- Name: `Git Bash`
- Command line: `C:\Program Files\Git\bin\bash.exe --login -i`
- Starting directory: the folder you cloned into

Set it as the default profile, then open a new tab. The loop is:

```sh
make build        # debug build
make test         # the workspace tests
make check        # what CI enforces; run it before you push
make fmt          # apply formatting
```

### Running the client you built

`cargo build` leaves the client at `target/debug/bravebot.exe`. Run it from there:

```sh
./target/debug/bravebot
```

To run it as plain `bravebot` from any folder, install it from the clone. Run this again after you
change the code:

```sh
cargo install --path crates/cli --locked
```

Cargo puts it in `~/.cargo/bin`, which `rustup` already added to your `PATH`.

### make implement-issues

`make implement-issues` claims GitHub issues for you and opens the client on them. It needs three
things beyond the build.

1. **GitHub CLI**, signed in as the account you commit as. In PowerShell:

   ```powershell
   winget install -e --id GitHub.cli
   ```

   In a new Git Bash tab:

   ```sh
   gh auth login
   ```

   Choose GitHub.com, HTTPS, and sign in with the browser.

2. **`bravebot` on `PATH`**, from the `cargo install` line above. The target opens the client by
   name. To open a different build, pass `BRAVEBOT=./target/debug/bravebot.exe`.

3. **A real terminal.** The script refuses to start without one and prints `the session needs a
   terminal on stdin and stdout`. Run it from Windows Terminal as set up above.

Then, for example:

```sh
make implement-issues ISSUES="123, 456"
```

An issue labelled `develop-on/linux` or `develop-on/macos` stops the run, because this host is
`windows`. Add `FORCE=1` to work it anyway. An issue labelled `develop-on/windows` is the one
that can only be developed here.

## What does not work yet

The full suite is not yet run on Windows. Most of it spawns a POSIX shell and drives a pty, and
whether Windows supports that is tracked as issue #88. CI runs three slices on a Windows runner:
the desktop application's helpers, the sandbox backend, and the tests over awkward file names. A
failure in another test on your machine may be that gap and not your setup.

`make check-windows` does not need a Windows machine. It lints the Windows target by
cross-compiling it in Docker, which is how CI checks the `#[cfg(windows)]` code that the other jobs
never compile. That and `make check-linux`, `check-msrv` and the cross-builds need **Docker
Desktop**. Install it only when you need one of them:

```powershell
winget install -e --id Docker.DockerDesktop
```

Docker Desktop uses WSL2 as its backend by default, so installing it may turn that Windows feature
on.

## If something fails

| Symptom | Cause and fix |
|---|---|
| `make: command not found` | open a new Git Bash window; if it persists, run `winget install -e --id ezwinports.make` in PowerShell again |
| `python3: command not found` | run the `cp` line in step 3 again |
| `Python was not found; run without arguments to install from the Microsoft Store` | the Store alias is still on; switch it off in App execution aliases |
| `linker 'gcc' not found`, or `linking with cc failed` | the MinGW linker is missing or `C:\msys64\mingw64\bin` is not on `PATH`; redo step 2 |
| the build script says a variable is not set | choose a build configuration in step 4 |
| recipes print `'sh' is not recognized` | you are in PowerShell or cmd; use Git Bash |
