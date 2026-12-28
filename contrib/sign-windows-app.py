#!/usr/bin/env python3
"""Sign a Windows app bundle, and put it in a signed installer.

    sign-windows-app.py [--unsigned] <app.tar> <out-setup.exe>

<app.tar> is what `make app-tars-windows` writes: an uncompressed tar of three things, the bundle
`Brave Bot-win32-<arch>` as `make app-bundles-windows` leaves it in ui/dist/, and beside it the
installer's two executables, `bravebot-desktop-setup.exe` and `bravebot-desktop-launcher.exe`.
SIGNTOOL holds the absolute path of signtool.exe, SIGNTOOL_ARGS holds the arguments it signs with,
separated by spaces, and AUTHENTICODE_HASH holds the SHA-1 thumbprint of the certificate. With
--unsigned, nothing is signed and none of the three is needed: that builds an installer to test
with.

The installer is the setup executable with the signed files appended to it, and signtool signs the
whole:

    setup.exe  = stub, payload, padding, trailer, and then the signature signtool appends
    payload    = archive, compressed as raw DEFLATE
    archive    = entry..., end
    entry      = u16 name length, name in UTF-8 with / between names, u64 size, contents
    end        = u16 0
    trailer    = b'BBSETUP\\0', u32 format 1, u32 compression 1, u64 payload offset, u64 payload
                 length, the payload's SHA-256

The script also writes the payload's SHA-256 into the stub's section `.bbsetup`. There the
cross-build left the magic b'BBDIGEST' and 32 zero bytes, and the hash replaces the zeros. Windows
maps the section into memory when the setup program starts. So the setup program can check that the
payload it reads from its file is the one it was signed with, even if the file changed after UAC
checked its signature.

All numbers are little-endian, and the entries are sorted by name. The bundle's files are under
`app/`, the signed launcher is `launcher.exe`, and a signed copy of the stub alone is `setup.exe`,
which the installer leaves behind to uninstall with. The padding makes everything before the
signature a multiple of eight bytes long, so that signtool appends the signature right after the
trailer, where the stub looks for it.

It is self-contained, so that it can run without the rest of this repository: it imports nothing
outside the standard library, reads nothing else from the tree, and runs under the Python on the
Windows build nodes, 3.12.

It treats the tar as untrusted input. It reads the tar itself and unpacks only what it has checked:
the layout above, made of regular files and directories with names that Windows takes for what they
say. The only program it starts is signtool, by the absolute path it is given, and signtool sees
only names the script chooses.
"""

from hashlib import sha256
from os import listdir, lstat, mkdir, replace, walk
from os.path import abspath, basename, getsize, isabs, join, relpath
from shutil import copyfile, copyfileobj, move, rmtree
from stat import S_ISDIR, S_ISREG
from struct import pack, unpack_from
from subprocess import DEVNULL, TimeoutExpired, run  # nosemgrep: gitlab.bandit.B404
from tarfile import TarError, open as open_tar
from tempfile import mkdtemp
from zlib import DEFLATED, compressobj

import os
import sys

SETTINGS = ('SIGNTOOL', 'SIGNTOOL_ARGS', 'AUTHENTICODE_HASH')

BUNDLE_PREFIX = 'Brave Bot-win32-'
STUB = 'bravebot-desktop-setup.exe'
LAUNCHER = 'bravebot-desktop-launcher.exe'
# A bundle has to hold these. The setup program copies the icon to the install root, where the Start
# menu entry finds it.
IN_BUNDLE = ('Brave Bot.exe', 'resources/bravebot-rpc.exe', 'resources/bravebot-ui-files.exe',
             'resources/bravebot-acp.exe', 'resources/icon.ico')

# Every executable in a bundle has the COFF machine this gives for Electron's name of its
# architecture.
MACHINES = {'x64': 0x8664, 'arm64': 0xAA64}

# This is larger than any bundle Electron makes by an order of magnitude, and small enough that a
# tar cannot fill the build node's disk. The script counts the bytes it writes, since the sizes a
# tar declares can be negative, and a sparse file can expand to any size.
MAX_TOTAL_BYTES = 2 << 30
# A bundle holds a few hundred files. Without a limit, a tar of empty files would cost nothing to
# make and as much as it likes to unpack.
MAX_MEMBERS = 10_000
# This leaves room for the headers of every member, and bounds what tarfile reads into memory.
MAX_TAR_BYTES = MAX_TOTAL_BYTES + MAX_MEMBERS * 4096
MAX_NAME_BYTES = 1024
MAX_REPORT_CHARACTERS = 1 << 16
SIGNTOOL_TIMEOUT_SECONDS = 1800

# Windows does not allow these characters in a name, or takes them to mean something else: a
# colon names a drive or an alternate data stream, a backslash separates names, and the rest are
# wildcards.
FORBIDDEN = frozenset('\\:*?"<>|')

# Windows opens these names as a device, whatever extension follows them.
RESERVED = frozenset(
    ['CON', 'PRN', 'AUX', 'NUL', 'CONIN$', 'CONOUT$']
    + [f'{port}{number}' for port in ('COM', 'LPT') for number in [*'123456789', '¹', '²', '³']])

MAGIC = b'BBSETUP\0'
HASH_SECTION = b'.bbsetup'
HASH_MAGIC = b'BBDIGEST'
FORMAT_VERSION = 1
DEFLATE = 1
TRAILER_BYTES = 64

PE32_PLUS = 0x20B
CHUNK_BYTES = 1 << 20


class Refusal(Exception):
    pass


def main(argv, environ):
    try:
        unsigned = argv[:1] == ['--unsigned']
        paths = argv[1:] if unsigned else argv
        if len(paths) != 2 or '--unsigned' in paths:
            raise Refusal('usage: sign-windows-app.py [--unsigned] <app.tar> <out-setup.exe>')
        signing = None if unsigned else _signing(environ)
        _sign_and_package(signing, paths[0], paths[1])
    except Refusal as refusal:
        _report(refusal)
        return 1
    return 0


# signtool is given by its absolute path, so that what runs does not depend on PATH or on the
# working directory.
def _signing(environ):
    missing = [name for name in SETTINGS if not environ.get(name)]
    if missing:
        raise Refusal('not set: ' + ', '.join(missing))
    signtool = environ['SIGNTOOL']
    if not isabs(signtool):
        raise Refusal(f'SIGNTOOL is {signtool}, not an absolute path')
    result = {
        'signtool': signtool,
        'sign': [signtool, *environ['SIGNTOOL_ARGS'].split(), '/sha1', environ['AUTHENTICODE_HASH']],
    }
    return result


# The working directory is not a TemporaryDirectory, for the reason sign-mac-app.py gives.
#
# The stub that heads the installer has to be unsigned, since signing it after the payload is
# appended is what covers the payload. The copy of it in the payload is signed with the rest, in
# one call to signtool, since every call reaches the HSM.
def _sign_and_package(signing, app_tar, out_setup):
    work = mkdtemp()
    try:
        bundle, arch, stub, launcher = _unpack(app_tar, work)
        files = _bundle_files(bundle)
        executables = [path for path in (join(bundle, *name.split('/')) for name in files) if _is_pe(path)]
        for path in [*executables, stub, launcher]:
            _check_machine(path, MACHINES[arch])
        if _certificate_table(stub) != (0, 0):
            raise Refusal(f'{STUB} is signed already')
        hash_offset = _hash_offset(stub)
        uninstaller = join(work, 'setup.exe')
        copyfile(stub, uninstaller)
        _sign(signing, [*executables, launcher, uninstaller], work)
        entries = [('app/' + name, join(bundle, *name.split('/'))) for name in files]
        entries += [('launcher.exe', launcher), ('setup.exe', uninstaller)]
        entries.sort(key=lambda entry: entry[0].encode())
        setup = join(work, 'out.exe')
        _assemble(stub, hash_offset, entries, setup)
        unsigned_length = getsize(setup)
        _sign(signing, [setup], work)
        _check_signature(signing, setup, unsigned_length)
        move(setup, out_setup)
    finally:
        rmtree(work)


def _unpack(app_tar, work):
    unpacked = join(work, 'unpacked')
    mkdir(unpacked)
    _extract(app_tar, unpacked)
    entries = listdir(unpacked)
    bundles = [entry for entry in entries if entry.startswith(BUNDLE_PREFIX)]
    if len(bundles) != 1 or sorted(entries) != sorted([*bundles, STUB, LAUNCHER]):
        raise Refusal(f'the tar holds {sorted(entries)}, not {BUNDLE_PREFIX}<arch>, {STUB} and {LAUNCHER}')
    arch = bundles[0][len(BUNDLE_PREFIX):]
    if arch not in MACHINES:
        raise Refusal(f'{bundles[0]} is not for {" or ".join(MACHINES)}')
    bundle = join(unpacked, bundles[0])
    if not S_ISDIR(lstat(bundle).st_mode):
        raise Refusal(f'{bundles[0]} is not a directory')
    for name in (STUB, LAUNCHER, *(f'{bundles[0]}/{name}' for name in IN_BUNDLE)):
        try:
            is_file = S_ISREG(lstat(join(unpacked, *name.split('/'))).st_mode)
        except FileNotFoundError:
            is_file = False
        if not is_file:
            raise Refusal(f'{name} is not a regular file')
    result = bundle, arch, join(unpacked, STUB), join(unpacked, LAUNCHER)
    return result


# The tar is read here and not by tar.exe, for the reasons sign-mac-app.py gives. Nothing is written
# that has not been checked: only regular files and directories, each once and after the directory
# it is in. Names are compared as NTFS compares them, without regard to case, so that no two
# members land on one file.
def _extract(app_tar, directory):
    if getsize(app_tar) > MAX_TAR_BYTES:
        raise Refusal(f'{basename(app_tar)} is larger than {MAX_TAR_BYTES} bytes')
    seen = set()
    total = 0
    try:
        with open_tar(app_tar, 'r:', encoding='utf-8', errors='strict') as tar:
            for member in tar:
                if len(seen) == MAX_MEMBERS:
                    raise Refusal(f'the tar holds more than {MAX_MEMBERS} members')
                names = _names(member)
                key = '/'.join(names).casefold()
                if key in seen:
                    raise Refusal(f'{member.name} is in the tar more than once')
                seen.add(key)
                path = join(directory, *names)
                if member.isdir():
                    mkdir(path)
                elif member.isreg():
                    if member.size < 0 or member.issparse():
                        raise Refusal(f'{member.name} is a sparse file or has a negative size')
                    with open(path, 'xb') as handle, tar.extractfile(member) as source:
                        while chunk := source.read(CHUNK_BYTES):
                            total += len(chunk)
                            if total > MAX_TOTAL_BYTES:
                                raise Refusal(f'the tar holds more than {MAX_TOTAL_BYTES} bytes')
                            handle.write(chunk)
                else:
                    raise Refusal(f'{member.name} is neither a regular file nor a directory')
    except (TarError, OSError, ValueError, IndexError, RecursionError) as error:
        raise Refusal(f'{basename(app_tar)} cannot be unpacked: {error!r}') from None


# This returns the names a member's path is made of. The path is no longer than the setup program
# takes in the payload, where the bundle's directory has a shorter name. No name may lead up or be
# empty, as in an absolute path, and none may hold a control character, which the setup program
# refuses as well. Windows drops a dot or a space at the end of a name, so `a.` would be `a`, and it
# opens a device for a reserved name, so `nul.txt` would be no file at all.
def _names(member):
    if len(member.name.encode()) > MAX_NAME_BYTES:
        raise Refusal(f'a name in the tar is longer than {MAX_NAME_BYTES} bytes')
    result = (member.name.rstrip('/') if member.isdir() else member.name).split('/')
    for name in result:
        is_odd = (name in ('', '.', '..') or name[-1] in '. '
                  or any(ord(character) < 32 or 127 <= ord(character) < 160 for character in name)
                  or not FORBIDDEN.isdisjoint(name)
                  or name.split('.')[0].rstrip(' ').upper() in RESERVED)
        if is_odd:
            raise Refusal(f'{member.name} is not a name for something inside the bundle')
    return result


def _bundle_files(bundle):
    result = []
    for directory, _, files in walk(bundle):
        for name in files:
            path = join(directory, name)
            if not S_ISREG(lstat(path).st_mode):
                raise Refusal(f'{relpath(path, bundle)} is not a regular file')
            result.append(relpath(path, bundle).replace(os.sep, '/'))
    result.sort()
    return result


def _is_pe(path):
    result = _pe_offset(path) is not None
    return result


# This returns the offset of a PE file's signature, or None if the file is not one.
def _pe_offset(path):
    with open(path, 'rb') as handle:
        header = handle.read(64)
        if len(header) < 64 or header[:2] != b'MZ':
            return None
        offset = unpack_from('<I', header, 60)[0]
        handle.seek(offset)
        signature = handle.read(4)
    result = offset if signature == b'PE\0\0' else None
    return result


# The bundle's two architectures sit side by side under names one word apart, and an installer
# for one architecture with an executable of the other in it would install an app that does not
# start.
def _check_machine(path, expected):
    offset = _pe_offset(path)
    if offset is None:
        raise Refusal(f'{basename(path)} is not a PE file')
    with open(path, 'rb') as handle:
        handle.seek(offset + 4)
        data = handle.read(2)
    if len(data) < 2:
        raise Refusal(f'{basename(path)} is not a PE file')
    machine = unpack_from('<H', data)[0]
    if machine != expected:
        raise Refusal(f'{basename(path)} is for machine {machine:#06x}, not {expected:#06x}')


# This returns the file offset and size of a PE32+ file's certificate table, which are both 0 if
# the file is unsigned.
def _certificate_table(path):
    offset = _pe_offset(path)
    if offset is None:
        raise Refusal(f'{basename(path)} is not a PE file')
    optional = offset + 24
    with open(path, 'rb') as handle:
        handle.seek(optional)
        header = handle.read(152)
    if len(header) < 152 or unpack_from('<H', header)[0] != PE32_PLUS:
        raise Refusal(f'{basename(path)} is not a 64-bit PE file')
    result = unpack_from('<II', header, 144)
    return result


# This returns where in the stub the payload's SHA-256 goes: after the magic at the start of the
# section `.bbsetup`.
def _hash_offset(path):
    offset = _pe_offset(path)
    with open(path, 'rb') as handle:
        handle.seek(offset + 4)
        header = handle.read(20)
        if len(header) < 20:
            raise Refusal(f'{basename(path)} is not a PE file')
        count = unpack_from('<H', header, 2)[0]
        handle.seek(offset + 24 + unpack_from('<H', header, 16)[0])
        table = handle.read(40 * count)
        if len(table) < 40 * count:
            raise Refusal(f'{basename(path)} ends inside its section table')
        sections = [unpack_from('<8sIIII', table, 40 * index) for index in range(count)]
        found = [section for section in sections if section[0] == HASH_SECTION]
        if len(found) != 1:
            raise Refusal(f'{basename(path)} does not have one section {HASH_SECTION.decode()}')
        _, virtual_size, _, raw_size, raw_offset = found[0]
        expected = HASH_MAGIC + bytes(32)
        handle.seek(raw_offset)
        if min(virtual_size, raw_size) < len(expected) or handle.read(len(expected)) != expected:
            raise Refusal(f'{basename(path)} does not have the magic and room for a hash in '
                          f'{HASH_SECTION.decode()}')
    result = raw_offset + len(HASH_MAGIC)
    return result


# signtool gets absolute paths with names chosen here, so that none can be taken for an option, and
# signtool picks how to sign a file by its contents and not by an extension the tar chose. The names
# also keep the command line short.
def _sign(signing, paths, work):
    if signing is None:
        return
    directory = abspath(mkdtemp(dir=work))
    neutral = [join(directory, f'{index}.exe') for index in range(len(paths))]
    for path, name in zip(paths, neutral):
        replace(path, name)
    _run([*signing['sign'], *neutral])
    _run([signing['signtool'], 'verify', '/pa', *neutral])
    for path, name in zip(paths, neutral):
        replace(name, path)


def _assemble(stub, hash_offset, entries, path):
    with open(path, 'xb') as out:
        with open(stub, 'rb') as handle:
            copyfileobj(handle, out)
        offset = out.tell()
        payload = _Deflated(out)
        for name, source in entries:
            encoded = name.encode()
            size = getsize(source)
            payload.write(pack('<H', len(encoded)) + encoded + pack('<Q', size))
            with open(source, 'rb') as handle:
                for chunk in iter(lambda: handle.read(CHUNK_BYTES), b''):
                    payload.write(chunk)
                    size -= len(chunk)
            if size:
                raise Refusal(f'{name} changed while it was read')
        payload.write(pack('<H', 0))
        payload.finish()
        length = out.tell() - offset
        out.write(b'\0' * (-(out.tell() + TRAILER_BYTES) % 8))
        out.write(MAGIC + pack('<IIQQ', FORMAT_VERSION, DEFLATE, offset, length) + payload.digest())
        out.seek(hash_offset)
        out.write(payload.digest())


# signtool puts the certificate table at the end of the file. The stub finds the trailer right
# before it, so the table has to begin where the trailer ends.
def _check_signature(signing, setup, unsigned_length):
    offset, size = _certificate_table(setup)
    if signing is None:
        if (offset, size) != (0, 0):
            raise Refusal(f'{basename(setup)} has a certificate table but was not signed')
    elif offset != unsigned_length or not size:
        raise Refusal(f'the signature of {basename(setup)} is at {offset}, not at {unsigned_length}')


# signtool inherits the environment, since the HSM's key storage provider reads its password from
# it.
def _run(command):
    try:
        completed = run(
            command, stdin=DEVNULL, capture_output=True, timeout=SIGNTOOL_TIMEOUT_SECONDS)
    except (OSError, TimeoutExpired) as error:
        raise Refusal(f'{basename(command[0])} {command[1]} failed: {error}') from None
    if completed.returncode != 0:
        output = (completed.stdout + completed.stderr).decode('utf-8', 'replace').strip()
        raise Refusal(f'{basename(command[0])} {command[1]} failed: {output}')


# signtool and what a tar names can say anything, and at any length. Printed as they are, they
# could pass for a line of someone else's output, drive the terminal they are shown on, or fill the
# job's log.
def _report(refusal):
    text = str(refusal)
    if len(text) > MAX_REPORT_CHARACTERS:
        text = text[:MAX_REPORT_CHARACTERS] + ' [cut short]'
    for line in text.split('\n'):
        shown = ''.join(
            character if character.isprintable() else character.encode('unicode_escape').decode()
            for character in line)
        print(f'sign-windows-app: {shown}', file=sys.stderr)


# This compresses the archive as it is written, and hashes what it writes.
class _Deflated:

    def __init__(self, out):
        self._out = out
        self._compressor = compressobj(9, DEFLATED, -15)
        self._hash = sha256()

    def write(self, data):
        self._emit(self._compressor.compress(data))

    def finish(self):
        self._emit(self._compressor.flush())

    def digest(self):
        result = self._hash.digest()
        return result

    def _emit(self, data):
        self._hash.update(data)
        self._out.write(data)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:], os.environ))
