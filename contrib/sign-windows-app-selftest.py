#!/usr/bin/env python3
"""These tests check what sign-windows-app.py unpacks, signs, packs and refuses, against a stand-in
for signtool.

The stand-in logs its arguments to a file beside it, where another file says whether signing and
verifying fail. It signs a file as signtool does as far as the script can tell: it appends a
certificate table, eight-byte aligned, and points the PE file's security directory at it. The
bundle is laid out as Electron's is, with PE files that are only their headers.
"""

from contextlib import redirect_stderr
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
from io import BytesIO, StringIO
from os import chmod, makedirs
from os.path import basename, dirname, exists, isabs, join, realpath
from struct import pack, unpack_from
from tarfile import TarInfo, open as open_tar
from tempfile import TemporaryDirectory
from unittest import TestCase, main
from zlib import decompressobj

import json
import sys
import tarfile

HERE = dirname(realpath(__file__))

STAND_IN = """#!{python}
import json, os, struct, sys
here = os.path.dirname(os.path.abspath(sys.argv[0]))
args = sys.argv[1:]
with open(os.path.join(here, "log"), "a") as handle:
    handle.write(json.dumps(args) + "\\n")
with open(os.path.join(here, "answers")) as handle:
    answers = json.load(handle)
if args[0] in answers["fail"]:
    sys.stderr.write(answers["message"])
    sys.exit(1)
def directory(data):
    return struct.unpack_from("<I", data, 60)[0] + 24 + 144
if args[0] == "verify":
    for path in args[2:]:
        data = open(path, "rb").read()
        if struct.unpack_from("<II", data, directory(data)) == (0, 0):
            sys.exit(1)
else:
    for path in args[args.index("/sha1") + 2:]:
        data = bytearray(open(path, "rb").read())
        data += bytes(-len(data) % 8)
        table = struct.pack("<IHH", 16, 0x200, 2) + b"cert" * 2
        struct.pack_into("<II", data, directory(data), len(data), len(table))
        open(path, "wb").write(bytes(data) + table)
"""

ANSWERS = {'fail': [], 'message': ''}

X64 = 0x8664
ARM64 = 0xAA64
ROOT = 'Brave Bot-win32-x64'
STUB = 'bravebot-desktop-setup.exe'
LAUNCHER = 'bravebot-desktop-launcher.exe'

# These are the bundle's files, relative to it, and the ones that are PE files.
EXECUTABLES = ('Brave Bot.exe', 'ffmpeg.dll', 'libEGL.dll', 'resources/bravebot-rpc.exe',
               'resources/bravebot-ui-files.exe', 'resources/bravebot-acp.exe')
DATA = {
    'LICENSE': b'licence',
    'LICENSES.chromium.html': b'<html>',
    'version': b'44.9.1',
    'resources/app.asar': b'asar' * 100,
    'resources/icon.ico': b'icon',
    'locales/en-US.pak': b'pak',
}

# These are where the section table of a stub that `_stub` builds begins, and where the hash goes in
# a stub with one section.
HASH_SECTION_AT = 64 + 24 + 240
HASH_AT = HASH_SECTION_AT + 40 + 8

SIGNTOOL_ARGS = 'sign /t http://timestamp.example /fd sha256 /sm'
THUMBPRINT = '0123456789abcdef0123456789abcdef01234567'


class Fixture(TestCase):

    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = realpath(directory.name)
        self.script = _load_script()
        self.signtool = _program(join(self.work, 'tools', 'signtool.exe'), STAND_IN)
        self.environ = {'SIGNTOOL': self.signtool, 'SIGNTOOL_ARGS': SIGNTOOL_ARGS,
                        'AUTHENTICODE_HASH': THUMBPRINT}
        self._answer()

    def _run(self, app_tar, *options, environ=None):
        out = Out(join(self.work, 'out', 'bravebot-app-windows-amd64-setup.exe'))
        makedirs(dirname(out.setup), exist_ok=True)
        errors = StringIO()
        with redirect_stderr(errors):
            out.status = self.script.main([*options, app_tar, out.setup],
                                          self.environ if environ is None else environ)
        out.errors = errors.getvalue()
        return out

    def _answer(self, **answers):
        with open(join(self.work, 'tools', 'answers'), 'w') as handle:
            json.dump({**ANSWERS, **answers}, handle)

    def _calls(self):
        log = join(self.work, 'tools', 'log')
        if not exists(log):
            return []
        with open(log) as handle:
            result = [json.loads(line) for line in handle]
        return result

    # This returns the members of a tar laid out as `make app-tars-windows` writes it, with any
    # changes `change` makes. `change` takes and returns a list of (name, content), where content
    # None is a directory.
    def _app_tar(self, machine=X64, root=ROOT, change=None, name='app.tar'):
        members = [(root, None), (f'{root}/resources', None), (f'{root}/locales', None)]
        members += [(f'{root}/{path}', _pe(machine, path.encode())) for path in EXECUTABLES]
        members += [(f'{root}/{path}', content) for path, content in DATA.items()]
        members += [(STUB, _stub(machine)), (LAUNCHER, _pe(machine, b'launcher'))]
        if change:
            members = change(members)
        result = _tar(join(self.work, name), [_member(*member) for member in members])
        return result


class SignWindowsAppTest(Fixture):

    def test_every_executable_is_signed_in_one_call_and_then_the_installer(self):
        out = self._run(self._app_tar())
        self.assertEqual(0, out.status, out.errors)
        calls = self._calls()
        self.assertEqual(['sign', 'verify', 'sign', 'verify'], [call[0] for call in calls])
        prefix = [*SIGNTOOL_ARGS.split(), '/sha1', THUMBPRINT]
        self.assertEqual(prefix, calls[0][:len(prefix)])
        signed = calls[0][len(prefix):]
        self.assertTrue(all(isabs(path) for path in signed))
        self.assertEqual([f'{index}.exe' for index in range(len(EXECUTABLES) + 2)],
                         [basename(path) for path in signed])
        self.assertEqual(['verify', '/pa', *signed], calls[1])
        self.assertEqual(prefix, calls[2][:len(prefix)])
        self.assertEqual(1, len(calls[2]) - len(prefix))

    def test_the_installer_is_the_stub_with_the_signed_files_and_a_trailer_then_signed(self):
        out = self._run(self._app_tar())
        self.assertEqual(0, out.status, out.errors)
        stub = _stub(X64)
        setup = Installer(out.setup)
        security = _directory(stub)
        with_hash = stub[:HASH_AT] + setup.payload_hash + stub[HASH_AT + 32:]
        self.assertEqual(with_hash[:security] + with_hash[security + 8:],
                         setup.data[:security] + setup.data[security + 8:len(stub)])
        self.assertEqual(len(stub), setup.payload_offset)
        self.assertEqual(setup.certificate_offset, setup.trailer_end)
        self.assertEqual(0, setup.trailer_end % 8)
        expected = {f'app/{path}' for path in [*EXECUTABLES, *DATA]} | {'launcher.exe', 'setup.exe'}
        self.assertEqual(expected, set(setup.files))
        self.assertEqual(sorted(name.encode() for name in setup.files), [name.encode() for name in setup.files])
        for path, content in DATA.items():
            self.assertEqual(content, setup.files[f'app/{path}'])
        for path in EXECUTABLES:
            self.assertEqual(_signed(_pe(X64, path.encode())), setup.files[f'app/{path}'])
        self.assertEqual(_signed(_pe(X64, b'launcher')), setup.files['launcher.exe'])
        self.assertEqual(_signed(stub), setup.files['setup.exe'])

    def test_an_arm64_bundle_makes_an_arm64_installer(self):
        out = self._run(self._app_tar(machine=ARM64, root='Brave Bot-win32-arm64'))
        self.assertEqual(0, out.status, out.errors)
        self.assertEqual(_signed(_pe(ARM64, b'launcher')), Installer(out.setup).files['launcher.exe'])

    def test_unsigned_builds_the_same_installer_without_signtool(self):
        out = self._run(self._app_tar(), '--unsigned', environ={})
        self.assertEqual(0, out.status, out.errors)
        self.assertEqual([], self._calls())
        setup = Installer(out.setup)
        self.assertEqual((0, 0), (setup.certificate_offset, setup.certificate_size))
        self.assertEqual(len(setup.data), setup.trailer_end)
        self.assertEqual(_stub(X64), setup.files['setup.exe'])
        self.assertEqual(setup.payload_hash, setup.data[HASH_AT:HASH_AT + 32])
        self.assertEqual(_pe(X64, b'Brave Bot.exe'), setup.files['app/Brave Bot.exe'])

    def test_nothing_runs_without_every_setting(self):
        for missing in self.environ:
            with self.subTest(missing=missing):
                environ = {name: value for name, value in self.environ.items() if name != missing}
                out = self._run(self._app_tar(), environ=environ)
                self.assertEqual(1, out.status)
                self.assertIn(missing, out.errors)
                self.assertEqual([], self._calls())
                self.assertFalse(exists(out.setup))

    def test_signtool_is_only_run_by_an_absolute_path(self):
        out = self._run(self._app_tar(), environ={**self.environ, 'SIGNTOOL': 'signtool.exe'})
        self.assertEqual(1, out.status)
        self.assertIn('not an absolute path', out.errors)

    def test_a_command_line_without_two_paths_is_refused(self):
        for argv in ([], ['app.tar'], ['--unsigned', 'app.tar'], ['a', 'b', 'c'], ['a', '--unsigned', 'b']):
            with self.subTest(argv=argv):
                errors = StringIO()
                with redirect_stderr(errors):
                    status = self.script.main(argv, self.environ)
                self.assertEqual(1, status)
                self.assertIn('usage', errors.getvalue())

    def test_signtool_sees_only_names_the_script_chooses(self):
        name = f'{ROOT}/resources/package.msix'
        out = self._run(self._app_tar(change=lambda members: members + [(name, _pe(X64, b'msix'))]))
        self.assertEqual(0, out.status, out.errors)
        for call in self._calls():
            self.assertNotIn('msix', ' '.join(call))
        self.assertEqual(_signed(_pe(X64, b'msix')), Installer(out.setup).files['app/resources/package.msix'])

    def test_signtool_that_does_not_finish_stops_the_run(self):
        slow = STAND_IN.replace('args = sys.argv[1:]', 'import time; time.sleep(30)\nargs = sys.argv[1:]')
        _program(self.signtool, slow)
        self.script.SIGNTOOL_TIMEOUT_SECONDS = 0.5
        out = self._run(self._app_tar())
        self.assertEqual(1, out.status)
        self.assertIn('signtool.exe sign failed: ', out.errors)
        self.assertIn('timed out', out.errors)
        self.assertFalse(exists(out.setup))

    def test_a_failure_to_sign_or_verify_stops_the_run(self):
        for step in ('sign', 'verify'):
            with self.subTest(step=step):
                self._answer(fail=[step], message=f'SignTool Error: {step}')
                out = self._run(self._app_tar())
                self.assertEqual(1, out.status)
                self.assertIn(f'signtool.exe {step} failed: SignTool Error: {step}', out.errors)
                self.assertFalse(exists(out.setup))

    def test_a_signature_anywhere_but_after_the_trailer_is_refused(self):
        moved = STAND_IN.replace('len(data), len(table)', 'len(data) + 8, len(table)')
        _program(self.signtool, moved)
        out = self._run(self._app_tar())
        self.assertEqual(1, out.status)
        self.assertIn('signature of', out.errors)

    def test_a_tar_that_is_not_the_layout_is_refused_before_anything_is_signed(self):
        changes = {
            'an extra entry': lambda members: members + [('extra', b'x')],
            'no stub': lambda members: [m for m in members if m[0] != STUB],
            'no launcher': lambda members: [m for m in members if m[0] != LAUNCHER],
            'a stub that is a directory': lambda members: [
                (STUB, None) if m[0] == STUB else m for m in members],
            'no Brave Bot.exe': lambda members: [m for m in members if m[0] != f'{ROOT}/Brave Bot.exe'],
            'no rpc helper': lambda members: [
                m for m in members if m[0] != f'{ROOT}/resources/bravebot-rpc.exe'],
            'no files helper': lambda members: [
                m for m in members if m[0] != f'{ROOT}/resources/bravebot-ui-files.exe'],
            'no editor server': lambda members: [
                m for m in members if m[0] != f'{ROOT}/resources/bravebot-acp.exe'],
            'no icon': lambda members: [m for m in members if m[0] != f'{ROOT}/resources/icon.ico'],
            'two bundles': lambda members: members + [('Brave Bot-win32-arm64', None)],
            'an unknown architecture': lambda members: [
                (m[0].replace(ROOT, 'Brave Bot-win32-ia32'), m[1]) for m in members],
            'a bundle that is a file': lambda members: [(ROOT, b'file')] + [
                m for m in members if not m[0].startswith(ROOT)],
        }
        for case, change in changes.items():
            with self.subTest(case=case):
                out = self._run(self._app_tar(change=change))
                self.assertEqual(1, out.status, case)
                self.assertEqual([], self._calls())
                self.assertFalse(exists(out.setup))

    def test_an_executable_for_the_other_architecture_is_refused(self):
        for name in (f'{ROOT}/Brave Bot.exe', f'{ROOT}/ffmpeg.dll', f'{ROOT}/resources/bravebot-rpc.exe',
                     f'{ROOT}/resources/bravebot-acp.exe', STUB, LAUNCHER):
            with self.subTest(name=name):
                change = _replacing(name, _pe(ARM64, b'other'))
                out = self._run(self._app_tar(change=change))
                self.assertEqual(1, out.status)
                self.assertIn('not 0x8664', out.errors)
                self.assertEqual([], self._calls())

    def test_a_pe_file_that_ends_after_its_signature_is_refused(self):
        truncated = b'MZ' + bytes(58) + pack('<I', 64) + b'PE\0\0'
        out = self._run(self._app_tar(change=_replacing(f'{ROOT}/ffmpeg.dll', truncated)))
        self.assertEqual(1, out.status)
        self.assertIn('ffmpeg.dll is not a PE file', out.errors)
        self.assertEqual([], self._calls())

    def test_a_stub_or_launcher_that_is_not_a_pe_file_is_refused(self):
        for name in (STUB, LAUNCHER):
            with self.subTest(name=name):
                out = self._run(self._app_tar(change=_replacing(name, b'MZ not a PE file')))
                self.assertEqual(1, out.status)
                self.assertIn('not a PE file', out.errors)

    def test_a_stub_without_one_section_for_the_hash_of_the_payload_is_refused(self):
        for case, stub in {
            'no section': _pe(X64, b'stub'),
            'two sections': _stub(X64, sections=2),
            'another magic': _stub(X64, slot=b'BBDIGESX' + bytes(32)),
            'a hash already': _stub(X64, slot=b'BBDIGEST' + bytes(31) + b'\1'),
            'too small a section': _stub(X64, size=39),
            'a table past the end': _stub(X64)[:HASH_SECTION_AT + 20],
        }.items():
            with self.subTest(case=case):
                out = self._run(self._app_tar(change=_replacing(STUB, stub)))
                self.assertEqual(1, out.status)
                self.assertIn(STUB, out.errors)
                self.assertEqual([], self._calls())

    def test_a_signed_stub_is_refused(self):
        out = self._run(self._app_tar(change=_replacing(STUB, _signed(_stub(X64)))))
        self.assertEqual(1, out.status)
        self.assertIn('signed already', out.errors)
        self.assertEqual([], self._calls())

    def test_a_name_windows_takes_for_something_else_is_refused_before_anything_is_signed(self):
        names = ['../outside', f'{ROOT}/../outside', '/absolute', f'{ROOT}//empty', f'{ROOT}/./here',
                 f'{ROOT}/back\\slash', f'{ROOT}/stream:data', f'{ROOT}/C:', f'{ROOT}/star*',
                 f'{ROOT}/question?', f'{ROOT}/quote"', f'{ROOT}/less<', f'{ROOT}/more>', f'{ROOT}/pipe|',
                 f'{ROOT}/dot.', f'{ROOT}/space ', f'{ROOT}/NUL', f'{ROOT}/nul.txt', f'{ROOT}/Con',
                 f'{ROOT}/aux .dll', f'{ROOT}/COM1.dll', f'{ROOT}/lpt9', f'{ROOT}/COM¹', f'{ROOT}/CONIN$',
                 f'{ROOT}/control\x01', f'{ROOT}/delete\x7f', f'{ROOT}/next\x85line', f'{ROOT}/c1\x9f',
                 f'{ROOT}/dot./file']
        for name in names:
            with self.subTest(name=name):
                out = self._run(self._app_tar(change=lambda members, name=name: members + [(name, b'x')]))
                self.assertEqual(1, out.status, name)
                self.assertEqual([], self._calls())
                self.assertFalse(exists(join(self.work, 'outside')))

    def test_names_that_are_only_like_reserved_ones_are_taken(self):
        names = [f'{ROOT}/console.dll', f'{ROOT}/COM10', f'{ROOT}/nullable.txt', f'{ROOT}/a.b.c']
        out = self._run(self._app_tar(change=lambda members: members + [(name, b'x') for name in names]))
        self.assertEqual(0, out.status, out.errors)
        files = Installer(out.setup).files
        self.assertTrue(all(f'app/{name[len(ROOT) + 1:]}' in files for name in names))

    def test_a_member_that_is_not_a_file_or_a_directory_is_refused(self):
        for kind in (tarfile.SYMTYPE, tarfile.LNKTYPE, tarfile.CHRTYPE, tarfile.BLKTYPE, tarfile.FIFOTYPE):
            with self.subTest(kind=kind):
                members = [_member(*member) for member in self._members()]
                members.append(_member(f'{ROOT}/link', kind=kind, link='Brave Bot.exe'))
                out = self._run(_tar(join(self.work, 'app.tar'), members))
                self.assertEqual(1, out.status)
                self.assertIn('neither a regular file nor a directory', out.errors)
                self.assertEqual([], self._calls())

    def test_two_members_that_ntfs_takes_for_one_file_are_refused(self):
        for twin in (f'{ROOT}/resources/APP.asar', f'{ROOT.upper()}', f'{ROOT}/Resources'):
            with self.subTest(twin=twin):
                content = None if twin.endswith(('X64', 'Resources')) else b'twin'
                out = self._run(self._app_tar(change=lambda members, t=twin, c=content: members + [(t, c)]))
                self.assertEqual(1, out.status)
                self.assertIn('more than once', out.errors)

    def test_a_file_in_a_directory_the_tar_has_not_made_is_refused(self):
        out = self._run(self._app_tar(change=lambda members: members + [(f'{ROOT}/missing/file', b'x')]))
        self.assertEqual(1, out.status)
        self.assertIn('cannot be unpacked', out.errors)

    def test_a_tar_larger_than_the_cap_is_refused(self):
        self.script.MAX_TOTAL_BYTES = 100
        out = self._run(self._app_tar())
        self.assertEqual(1, out.status)
        self.assertIn('more than 100 bytes', out.errors)

    def test_a_sparse_file_or_a_negative_size_is_refused_before_anything_is_signed(self):
        cases = {
            'a sparse file': {'GNU.sparse.map': '0,0', 'GNU.sparse.size': '10000'},
            'a negative real size': {'GNU.sparse.realsize': str(-(1 << 62))},
        }
        for case, headers in cases.items():
            with self.subTest(case=case):
                out = self._run(self._app_tar_with_odd_member(headers))
                self.assertEqual(1, out.status, case)
                self.assertIn('odd is a sparse file or has a negative size', out.errors)
                self.assertEqual([], self._calls())
                self.assertFalse(exists(out.setup))

    # tarfile stops reading at a negative size since Python 3.12.12, and seeks back by it before.
    def test_a_member_with_a_negative_size_ends_or_refuses_the_tar(self):
        out = self._run(self._app_tar_with_odd_member({'size': '-4096'}))
        self.assertEqual(1, out.status)
        self.assertEqual([], self._calls())
        self.assertFalse(exists(out.setup))

    def test_a_tar_with_too_many_members_is_refused(self):
        self.script.MAX_MEMBERS = 5
        out = self._run(self._app_tar())
        self.assertEqual(1, out.status)
        self.assertIn('more than 5 members', out.errors)

    def test_a_tar_file_larger_than_the_cap_is_refused_before_it_is_read(self):
        self.script.MAX_TAR_BYTES = 1000
        out = self._run(self._app_tar())
        self.assertEqual(1, out.status)
        self.assertIn('larger than 1000 bytes', out.errors)

    def test_a_name_longer_than_the_setup_program_takes_is_refused_without_repeating_it(self):
        name = f'{ROOT}/' + 'long' * 300
        out = self._run(self._app_tar(change=lambda members: members + [(name, b'x')]))
        self.assertEqual(1, out.status)
        self.assertIn('longer than 1024 bytes', out.errors)
        self.assertNotIn('longlong', out.errors)
        self.assertEqual([], self._calls())

    def test_only_a_plain_tar_is_read(self):
        compressed = join(self.work, 'app.tar.gz')
        with open_tar(compressed, 'w:gz') as tar:
            for info, content in (_member(*member) for member in self._members()):
                tar.addfile(info, content)
        out = self._run(compressed)
        self.assertEqual(1, out.status)
        self.assertIn('cannot be unpacked', out.errors)

    def test_a_tar_in_any_of_the_formats_tar_writes_is_taken(self):
        for tar_format in (tarfile.USTAR_FORMAT, tarfile.GNU_FORMAT, tarfile.PAX_FORMAT):
            with self.subTest(tar_format=tar_format):
                path = _tar(join(self.work, f'{tar_format}.tar'),
                            [_member(*member) for member in self._members()], tar_format)
                self.assertEqual(0, self._run(path).status)

    def test_what_a_tar_names_cannot_pass_for_a_line_of_output_or_drive_the_terminal(self):
        name = f'{ROOT}/\x1b[2Jcleared\nsign-windows-app: forged'
        out = self._run(self._app_tar(change=lambda members: members + [(name, b'x')]))
        self.assertEqual(1, out.status)
        self.assertNotIn('\x1b', out.errors)
        self.assertIn('\\x1b[2J', out.errors)
        lines = out.errors.splitlines()
        self.assertTrue(lines)
        for line in lines:
            self.assertTrue(line.startswith('sign-windows-app: '), line)

    def test_a_line_break_other_than_a_newline_is_shown_escaped(self):
        name = f'{ROOT}/next\x85sign-windows-app: forged\u2028line'
        out = self._run(self._app_tar(change=lambda members: members + [(name, b'x')]))
        self.assertEqual(1, out.status)
        self.assertEqual(1, len(out.errors.split('\n')) - 1, out.errors)
        self.assertIn('\\x85', out.errors)
        self.assertIn('\\u2028', out.errors)

    def test_what_signtool_says_is_cut_short_in_the_log(self):
        self._answer(fail=['sign'], message='x' * (self.script.MAX_REPORT_CHARACTERS * 4))
        out = self._run(self._app_tar())
        self.assertEqual(1, out.status)
        self.assertLess(len(out.errors), self.script.MAX_REPORT_CHARACTERS + 100)
        self.assertIn('[cut short]', out.errors)

    def test_what_signtool_says_cannot_drive_the_terminal(self):
        self._answer(fail=['sign'], message='\x1b]0;title\x07‮evil')
        out = self._run(self._app_tar())
        self.assertEqual(1, out.status)
        self.assertNotIn('\x1b', out.errors)
        self.assertNotIn('‮', out.errors)
        self.assertIn('\\u202e', out.errors)

    # This returns a tar with a member right after the bundle's directory, before any file the
    # layout needs, whose pax header holds `headers`.
    def _app_tar_with_odd_member(self, headers):
        odd, content = _member(f'{ROOT}/odd', b'x' * 512)
        odd.pax_headers = headers
        members = [_member(*member) for member in self._members()]
        members.insert(1, (odd, content))
        result = _tar(join(self.work, 'app.tar'), members)
        return result

    def _members(self):
        result = []
        self._app_tar(change=lambda members: result.extend(members) or members, name='scratch.tar')
        return result


class Out:

    def __init__(self, setup):
        self.setup = setup
        self.status = None
        self.errors = None


# This reads an installer as the stub does: it finds the trailer just before the certificate table,
# or at the end.
class Installer:

    def __init__(self, path):
        with open(path, 'rb') as handle:
            self.data = handle.read()
        self.certificate_offset, self.certificate_size = unpack_from('<II', self.data, _directory(self.data))
        self.trailer_end = self.certificate_offset or len(self.data)
        trailer = self.data[self.trailer_end - 64:self.trailer_end]
        self.payload_hash = trailer[32:]
        magic, version, compression, self.payload_offset, length = unpack_from('<8sIIQQ', trailer)
        if (magic, version, compression) != (b'BBSETUP\0', 1, 1):
            raise AssertionError(f'trailer {trailer!r}')
        payload = self.data[self.payload_offset:self.payload_offset + length]
        if sha256(payload).digest() != trailer[32:]:
            raise AssertionError('the payload does not have the hash in the trailer')
        archive = decompressobj(-15).decompress(payload)
        self.files = {}
        position = 0
        while True:
            size = unpack_from('<H', archive, position)[0]
            position += 2
            if not size:
                break
            name = archive[position:position + size].decode()
            position += size
            length = unpack_from('<Q', archive, position)[0]
            position += 8
            self.files[name] = archive[position:position + length]
            position += length
        if position != len(archive):
            raise AssertionError('the archive goes on after its end')


def _load_script():
    spec = spec_from_file_location('sign_windows_app', join(HERE, 'sign-windows-app.py'))
    result = module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


def _program(path, source):
    makedirs(dirname(path), exist_ok=True)
    with open(path, 'w') as handle:
        handle.write(source.format(python=sys.executable))
    chmod(path, 0o755)
    return path


# This builds the headers of a PE32+ file for `machine`, and puts `body` after them.
def _pe(machine, body):
    dos = b'MZ' + bytes(58) + pack('<I', 64)
    coff = b'PE\0\0' + pack('<HHIIIHH', machine, 0, 0, 0, 0, 240, 0x22)
    optional = pack('<H', 0x20B) + bytes(238)
    result = dos + coff + optional + body
    return result


# This builds the setup program as the cross-build does, as far as the script can tell: a PE file
# whose one section `.bbsetup` holds the magic and room for the payload's hash, unless `slot` says
# otherwise.
def _stub(machine, slot=b'BBDIGEST' + bytes(32), size=40, sections=1):
    dos = b'MZ' + bytes(58) + pack('<I', 64)
    coff = b'PE\0\0' + pack('<HHIIIHH', machine, sections, 0, 0, 0, 240, 0x22)
    optional = pack('<H', 0x20B) + bytes(238)
    table = b''.join(pack('<8sIIIIIIHHI', b'.bbsetup', size, 0x1000 * (1 + index), size,
                          HASH_SECTION_AT + 40 * sections + 40 * index, 0, 0, 0, 0, 0x40000040)
                     for index in range(sections))
    result = dos + coff + optional + table + slot * sections + b'stub'
    return result


# This returns what the stand-in makes of `pe` when it signs it.
def _signed(pe):
    data = bytearray(pe + bytes(-len(pe) % 8))
    table = pack('<IHH', 16, 0x200, 2) + b'cert' * 2
    data[_directory(data):_directory(data) + 8] = pack('<II', len(data), len(table))
    result = bytes(data) + table
    return result


def _directory(data):
    result = unpack_from('<I', data, 60)[0] + 24 + 144
    return result


def _replacing(name, content):
    def result(members):
        return [(member[0], content) if member[0] == name else member for member in members]
    return result


def _tar(path, members, tar_format=tarfile.PAX_FORMAT):
    with open_tar(path, 'w', format=tar_format) as tar:
        for info, content in members:
            tar.addfile(info, content)
    return path


# This builds a member of a tar and its content, as TarFile.addfile takes them. Content None is a
# directory.
def _member(name, content=b'', kind=None, link=''):
    result = TarInfo(name)
    if kind is not None:
        result.type = kind
        result.linkname = link
        return result, None
    if content is None:
        result.type = tarfile.DIRTYPE
        result.mode = 0o755
        return result, None
    result.size = len(content)
    result.mode = 0o644
    return result, BytesIO(content)


if __name__ == '__main__':
    main()
