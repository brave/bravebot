#!/usr/bin/env python3
"""Sign, notarise and staple a Mac app bundle, and ship it in a signed, notarised disk image.

    sign-mac-app.py <bundle.tar> <out.dmg>

<bundle.tar> is what `make app-tars` writes: an uncompressed tar of one directory, `Brave
Bot-darwin-<arch>`, as `make app-bundles` leaves it in ui/dist/: `Brave Bot.app` beside Electron's
`LICENSE`, `LICENSES.chromium.html` and `version`. SIGN_IDENTITY names a Developer ID Application identity in
the keychain search list, and APPLE_ID, APPLE_ID_PASSWORD and APPLE_TEAM_ID the account that
submits to Apple's notary service.

It is self-contained, so that it can run without the rest of this repository: it imports nothing
outside the standard library, reads nothing else from the tree, embeds the entitlements it signs
with, calls each tool by its absolute path, and runs under the Python macOS ships, 3.9.

It treats the bundle as untrusted input. It reads the tar itself and unpacks only what it has
checked: the layout above, with no link in it that leads anywhere but further into it. It gives
no tool the credentials in its environment, and it lets codesign, which signs whatever file a
bundle's Info.plist names, write only to its working directory.
"""

from os import chmod, listdir, lstat, mkdir, rename, symlink, walk
from os.path import basename, isabs, join, realpath
from plistlib import dump
from shutil import copyfileobj, move, rmtree
from stat import S_ISDIR, S_ISREG
from subprocess import run  # nosemgrep: gitlab.bandit.B404
from tarfile import TarError, open as open_tar
from tempfile import mkdtemp
from time import sleep

import json
import os
import sys

TOOLS = {
    'codesign': '/usr/bin/codesign',
    'ditto': '/usr/bin/ditto',
    'hdiutil': '/usr/bin/hdiutil',
    'sandbox-exec': '/usr/bin/sandbox-exec',
    'spctl': '/usr/sbin/spctl',
    'xcrun': '/usr/bin/xcrun',
}

CREDENTIALS = ('SIGN_IDENTITY', 'APPLE_ID', 'APPLE_ID_PASSWORD', 'APPLE_TEAM_ID')

# What a tool is started with, besides a PATH of system directories: where the user's keychains
# and temporary files are, and which Xcode to use.
INHERITED = ('HOME', 'USER', 'LOGNAME', 'TMPDIR', 'DEVELOPER_DIR')
SYSTEM_PATH = '/usr/bin:/bin:/usr/sbin:/sbin'

# Where codesign may write: the working directory, and nowhere else.
JAIL = ('(version 1)(allow default)(deny file-write*)'
        '(allow file-write* (subpath (param "WORK")) (literal "/dev/null"))')

APP = 'Brave Bot.app'
LICENCES = ('LICENSE', 'LICENSES.chromium.html')
BESIDE_APP = {APP, 'version', *LICENCES}

# Every Electron process needs to compile JavaScript, which the hardened runtime forbids unless the
# executable is allowed JIT. Those are the app and its helper apps. Nothing else gets entitlements.
ENTITLEMENTS = {'com.apple.security.cs.allow-jit': True}

# The first four bytes of a Mach-O file, thin or universal, in either byte order.
MACH_O_MAGIC = {
    bytes.fromhex(magic)
    for magic in ('feedface', 'cefaedfe', 'feedfacf', 'cffaedfe', 'cafebabe', 'bebafeca')
}

STAPLE_ATTEMPTS = 3
STAPLE_PAUSE_SECONDS = 30


class Refusal(Exception):
    pass


def main(argv, environ, tools, pause):
    try:
        if len(argv) != 2:
            raise Refusal('usage: sign-mac-app.py <bundle.tar> <out.dmg>')
        missing = [name for name in CREDENTIALS if not environ.get(name)]
        if missing:
            raise Refusal('not set: ' + ', '.join(missing))
        credentials = {name: environ[name] for name in CREDENTIALS}
        _sign_and_package(tools, pause, credentials, argv[0], argv[1])
    except Refusal as refusal:
        _report(refusal)
        return 1
    return 0


# The working directory is not a TemporaryDirectory. When that of Python 3.9 cannot remove a file,
# it changes the mode of whatever a link in its place points to, anywhere on the machine.
def _sign_and_package(tools, pause, credentials, bundle_tar, out_dmg):
    work = mkdtemp()
    try:
        stage = _unpack(bundle_tar, work)
        app = join(stage, APP)
        _sign_app(tools, credentials['SIGN_IDENTITY'], app, work)
        _notarise(tools, credentials, _zip(tools, app, work))
        _staple(tools, pause, app)
        _assess(tools, ['-t', 'exec'], app)
        # Made only now, so that nothing before could be led through it to what is installed here.
        symlink('/Applications', join(stage, 'Applications'))
        dmg = join(work, basename(out_dmg))
        _run([tools['hdiutil'], 'create', '-quiet', '-volname', 'Brave Bot', '-srcfolder', stage, '-ov',
              '-format', 'UDZO', dmg])
        _sign(tools, credentials['SIGN_IDENTITY'], work, dmg, runtime=False)
        _notarise(tools, credentials, dmg)
        _staple(tools, pause, dmg)
        _assess(tools, ['-t', 'open', '--context', 'context:primary-signature'], dmg)
        move(dmg, out_dmg)
    finally:
        rmtree(work)


# The disk image's folder is built from what the tar unpacked, so nothing is copied after it has
# been checked: the app and the licences are moved into it. The app has to be a directory and what
# is beside it regular files, because a link is checked where it was unpacked but followed from
# that folder, where other names are beside it.
def _unpack(bundle_tar, work):
    unpacked = join(work, 'unpacked')
    mkdir(unpacked)
    _extract(bundle_tar, unpacked)
    entries = listdir(unpacked)
    if len(entries) != 1 or not entries[0].startswith('Brave Bot-darwin-'):
        raise Refusal(f'the tar holds {sorted(entries)}, not one Brave Bot-darwin-<arch> directory')
    bundle = join(unpacked, entries[0])
    if not S_ISDIR(lstat(bundle).st_mode):
        raise Refusal(f'{entries[0]} is not a directory')
    names = set(listdir(bundle))
    if names - BESIDE_APP or {APP, *LICENCES} - names:
        raise Refusal(f'{entries[0]} holds {sorted(names)}, not {sorted(BESIDE_APP)}')
    for name in names:
        is_expected = S_ISDIR if name == APP else S_ISREG
        if not is_expected(lstat(join(bundle, name)).st_mode):
            raise Refusal(f'{name} is not a {"directory" if name == APP else "regular file"}')
    result = join(work, 'stage')
    mkdir(result)
    for name in (APP, *LICENCES):
        rename(join(bundle, name), join(result, name))
    return result


# The tar is read here and not by tar(1), which takes a zip or a disk image for a tar as well, and
# starts whatever decompressor it finds on PATH. Nothing is written that has not been checked:
# only regular files, directories and links, each once and after the directory it is in, with a
# mode chosen here. Links are made last, so that nothing is written through one.
def _extract(bundle_tar, directory):
    links = []
    try:
        with open_tar(bundle_tar, 'r:') as tar:
            for member in tar:
                path = join(directory, *_names(member))
                if member.issym():
                    links.append((_target(member), path))
                elif member.isdir():
                    mkdir(path)
                    chmod(path, 0o755)
                elif member.isreg():
                    with open(path, 'xb') as handle:
                        copyfileobj(tar.extractfile(member), handle)
                    chmod(path, 0o755 if member.mode & 0o100 else 0o644)
                else:
                    raise Refusal(f'{member.name} is neither a regular file, a directory nor a symbolic link')
        for target, path in links:
            symlink(target, path)
    except (TarError, OSError, ValueError) as error:
        raise Refusal(f'{basename(bundle_tar)} cannot be unpacked: {error}') from None


# The names a member's path is made of. None may lead up or be empty, as in an absolute path, and
# none may hold a control character, because what the tools say about a path is read by the line.
# A directory's name may end in a slash: the tarfile of Python 3.9 leaves it on a name that GNU tar
# wrote out in full because it did not fit the header.
def _names(member):
    result = (member.name.rstrip('/') if member.isdir() else member.name).split('/')
    leads_out = any(name in ('', '.', '..') for name in result)
    if leads_out or any(ord(character) < 32 for character in member.name):
        raise Refusal(f'{member.name} is not a name for something inside the bundle')
    return result


# A link may only lead further down from where it is, so no chain of links leaves the tree: no
# absolute target and no `..`, which is all Electron's own frameworks need.
def _target(member):
    result = member.linkname
    if isabs(result) or '..' in result.split('/'):
        raise Refusal(f'{member.name} links to {result}, outside the directory it is in')
    return result


# Inside out: everything is signed before what contains it, because signing a bundle seals the
# signatures of what is in it. Each signature has the hardened runtime and a secure timestamp, which
# notarisation requires, and none is made with --deep, which would apply one set of entitlements to
# everything.
def _sign_app(tools, identity, app, work):
    entitlements = join(work, 'entitlements.plist')
    with open(entitlements, 'wb') as handle:
        dump(ENTITLEMENTS, handle)
    for path in _signing_order(app):
        _sign(tools, identity, work, path, entitlements if path.endswith('.app') else None)
    _run([tools['codesign'], '--verify', '--deep', '--strict', '--verbose=2', app])


def _signing_order(app):
    found = []
    for directory, subdirectories, files in walk(app):
        for name in subdirectories:
            if name.endswith(('.app', '.framework')):
                found.append(join(directory, name))
        for name in files:
            path = join(directory, name)
            if S_ISREG(lstat(path).st_mode) and _is_mach_o(path):
                found.append(path)
    found.sort(key=lambda path: path.count('/'), reverse=True)
    result = found + [app]
    return result


def _is_mach_o(path):
    with open(path, 'rb') as handle:
        result = handle.read(4) in MACH_O_MAGIC
    return result


# codesign signs whatever file a bundle's Info.plist names as its executable, wherever that file
# is, and more than one key can name it. So codesign runs where it can write only to the working
# directory, and what it then reports as the executable has to be inside what it was given: a file
# it could only read would otherwise leave its hashes in the signature.
def _sign(tools, identity, work, path, entitlements=None, runtime=True):
    command = [tools['codesign'], '--force', '--sign', identity, '--timestamp']
    if runtime:
        command += ['--options', 'runtime']
    if entitlements:
        command += ['--entitlements', entitlements]
    _run(command + [path], jail=[tools['sandbox-exec'], '-D', f'WORK={realpath(work)}', '-p', JAIL])
    displayed = _start([tools['codesign'], '--display', '--verbose=2', path]).stderr.split('\n')
    executables = [line[len('Executable='):] for line in displayed if line.startswith('Executable=')]
    if len(executables) != 1 or not _is_within(executables[0], path):
        raise Refusal(f'{path} was signed with the executable {executables}, which is not inside it')


def _is_within(path, container):
    result = (realpath(path) + '/').startswith(realpath(container) + '/')
    return result


# notarytool uploads a zip of an app, which ditto makes with the app's links and metadata intact.
def _zip(tools, app, work):
    result = join(work, 'app.zip')
    _run([tools['ditto'], '-c', '-k', '--keepParent', app, result])
    return result


# The submission has to end Accepted whatever notarytool's exit status is, since only Accepted
# produces a ticket to staple. On anything else, the service's log says why, and it is in the refusal,
# which is printed escaped, since the log quotes names from the tar.
# Without a terminal to ask on, notarytool takes the password as an argument or from a profile
# stored in the keychain beforehand, and no other way. As an argument, any process on the machine
# can read it while notarytool runs.
def _notarise(tools, credentials, path):
    account = ['--apple-id', credentials['APPLE_ID'], '--password', credentials['APPLE_ID_PASSWORD'],
               '--team-id', credentials['APPLE_TEAM_ID']]
    submitted = _start([tools['xcrun'], 'notarytool', 'submit', path, *account, '--wait', '--timeout', '1h',
                        '--output-format', 'json'])
    try:
        answer = json.loads(submitted.stdout)
    except ValueError:
        raise Refusal(
            f'notarytool gave no result for {basename(path)}: {submitted.stderr.strip()}') from None
    if answer.get('status') != 'Accepted':
        log = _start([tools['xcrun'], 'notarytool', 'log', str(answer.get('id')), *account])
        raise Refusal(f'the notary service answered {answer.get("status")} for {basename(path)}\n'
                      + (log.stdout + log.stderr).strip())


# The ticket of an accepted submission can take a while to reach the servers stapler asks.
def _staple(tools, pause, path):
    for attempt in range(1, STAPLE_ATTEMPTS + 1):
        stapled = _start([tools['xcrun'], 'stapler', 'staple', path])
        if stapled.returncode == 0:
            break
        if attempt == STAPLE_ATTEMPTS:
            raise Refusal(f'stapler could not staple {basename(path)}: {stapled.stderr.strip()}')
        pause(STAPLE_PAUSE_SECONDS)
    _run([tools['xcrun'], 'stapler', 'validate', path])


# spctl also accepts what Apple itself signed, and anything a person has approved by hand, so its
# exit status alone does not say the item is notarised. Its source has to be.
def _assess(tools, kind, path):
    assessed = _start([tools['spctl'], '-a', *kind, '-vv', path])
    verdict = assessed.stdout + assessed.stderr
    if assessed.returncode != 0 or 'source=Notarized Developer ID' not in verdict:
        raise Refusal(f'{basename(path)} is not accepted as notarised Developer ID: {verdict.strip()}')


def _run(command, jail=()):
    completed = _start([*jail, *command])
    if completed.returncode != 0:
        raise Refusal(f'{basename(command[0])} {command[1]} failed: {completed.stderr.strip()}')


# A tool gets none of the environment it has no use for, which leaves the credentials out, and a
# PATH on which whatever it starts by name is the system's.
def _start(command):
    environment = {name: os.environ[name] for name in INHERITED if name in os.environ}
    result = run(command, capture_output=True, text=True, env={**environment, 'PATH': SYSTEM_PATH})
    return result


# A name in the tar and what a tool says about it can hold any character. Printed as they are,
# they could pass for a line of someone else's output or drive the terminal they are shown on.
def _report(refusal):
    for line in str(refusal).splitlines():
        shown = ''.join(
            character if character.isprintable() else character.encode('unicode_escape').decode()
            for character in line)
        print(f'sign-mac-app: {shown}', file=sys.stderr)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:], os.environ, TOOLS, sleep))
