#!/usr/bin/env python3
"""What sign-mac-app.py unpacks, signs and refuses, against stand-ins for Apple's tools.

One stand-in program plays codesign, ditto, hdiutil, sandbox-exec, spctl and xcrun, by the name it
is run under. It logs its arguments and environment to a file beside it, where another file says
how the notary service, stapler, spctl and codesign answer. The bundle is laid out as Electron's
is, with Mach-O files that are only their magic number.

What a bundle can make the real codesign do cannot be shown with a stand-in. On a Mac, those
attacks are run against the real codesign and sandbox-exec, with ad-hoc signatures.
"""

from contextlib import redirect_stderr
from gzip import compress
from importlib.util import module_from_spec, spec_from_file_location
from io import BytesIO, StringIO
from os import chmod, lstat, makedirs, symlink
from os.path import dirname, exists, isdir, join, realpath
from plistlib import dumps
from shutil import rmtree
from stat import S_IMODE
from subprocess import run  # nosemgrep: gitlab.bandit.B404
from tarfile import TarInfo, open as open_tar
from tempfile import TemporaryDirectory
from unittest import TestCase, main, skipUnless
from zipfile import ZipFile

import json
import os
import sys
import tarfile

HERE = dirname(realpath(__file__))

STAND_IN = """#!{python}
import json, os, sys
here = os.path.dirname(os.path.abspath(sys.argv[0]))
name = os.path.basename(sys.argv[0])
args = sys.argv[1:]
with open(os.path.join(here, "log"), "a") as handle:
    handle.write(json.dumps({{"tool": name, "args": args, "environ": dict(os.environ)}}) + "\\n")
with open(os.path.join(here, "answers")) as handle:
    answers = json.load(handle)
if name == "sandbox-exec":
    command = args[args.index("-p") + 2:]
    os.execv(command[0], command)
elif name == "ditto":
    open(args[-1], "w").write(name)
elif name == "hdiutil":
    folder = args[args.index("-srcfolder") + 1]
    paths = {{entry: os.path.join(folder, entry) for entry in os.listdir(folder)}}
    links = {{entry: os.readlink(path) if os.path.islink(path) else None for entry, path in paths.items()}}
    json.dump(links, open(args[-1], "w"))
elif name == "spctl":
    sys.stderr.write(answers["spctl"])
elif name == "codesign" and "--display" in args:
    sys.stderr.write("Executable=" + (answers["executable"] or args[-1]) + "\\n")
elif args[:2] == ["notarytool", "submit"]:
    print(json.dumps({{"id": "submission", "status": answers["status"]}}))
elif args[:2] == ["notarytool", "log"]:
    sys.stdout.write(answers["log"])
elif args[:2] == ["stapler", "staple"] and answers["staple_failures"]:
    answers["staple_failures"] -= 1
    with open(os.path.join(here, "answers"), "w") as handle:
        json.dump(answers, handle)
    sys.stderr.write("Record not found")
    sys.exit(65)
"""

ANSWERS = {'status': 'Accepted', 'spctl': 'accepted\nsource=Notarized Developer ID', 'staple_failures': 0,
           'executable': None, 'log': ''}

# The real codesign, with every signature made ad hoc, so that it needs no identity.
AD_HOC_CODESIGN = """#!{python}
import os, sys
args = sys.argv[1:]
if "--sign" in args:
    args[args.index("--sign") + 1] = "-"
    args.remove("--timestamp")
os.execv("/usr/bin/codesign", ["codesign"] + args)
"""

REAL_SANDBOX_EXEC = '/usr/bin/sandbox-exec'
REAL_MACH_O = '/bin/ls'

# Leaves a file beside itself when it is run, which nothing found on PATH should be.
ON_PATH = """#!/bin/sh
touch "$(dirname "$0")/ran"
"""

MACH_O = bytes.fromhex('cffaedfe') + b'\0' * 12

ROOT = 'Brave Bot-darwin-arm64'
APP = 'Brave Bot.app'
RESOURCES = f'{ROOT}/{APP}/Contents/Resources'
FRAMEWORK = 'Contents/Frameworks/Electron Framework.framework'
HELPER = 'Contents/Frameworks/Brave Bot Helper (Renderer).app'
SQUIRREL = 'Contents/Frameworks/Squirrel.framework'

# Every Mach-O file and bundle in the fixture, relative to the app, and so everything to be signed.
SIGNED = {
    '',
    'Contents/MacOS/Brave Bot',
    'Contents/Resources/bravebot-rpc',
    'Contents/Resources/bravebot-ui-files',
    'Contents/Resources/bravebot-acp',
    FRAMEWORK,
    f'{FRAMEWORK}/Versions/A/Electron Framework',
    f'{FRAMEWORK}/Versions/A/Libraries/libffmpeg.dylib',
    f'{FRAMEWORK}/Versions/A/Helpers/chrome_crashpad_handler',
    HELPER,
    f'{HELPER}/Contents/MacOS/Brave Bot Helper (Renderer)',
    SQUIRREL,
    f'{SQUIRREL}/Versions/A/Squirrel',
    f'{SQUIRREL}/Versions/A/Resources/ShipIt',
}

CREDENTIALS = {
    'SIGN_IDENTITY': 'Developer ID Application: Example (TEAM)',
    'APPLE_ID': 'notary@example.com',
    'APPLE_ID_PASSWORD': 'app-specific-password',
    'APPLE_TEAM_ID': 'TEAM',
}


class Fixture(TestCase):

    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = realpath(directory.name)
        self.script = _load_script()
        self.pauses = []
        self.tools = _stand_ins(join(self.work, 'tools'))
        self._answer()

    def _run(self, bundle, credentials=CREDENTIALS):
        out = Out(join(self.work, 'out', 'bravebot-app-darwin-arm64.dmg'))
        makedirs(dirname(out.dmg), exist_ok=True)
        errors = StringIO()
        with redirect_stderr(errors):
            out.status = self.script.main([bundle, out.dmg], credentials, self.tools, self.pauses.append)
        out.errors = errors.getvalue()
        return out

    def _answer(self, **answers):
        with open(join(self.work, 'tools', 'answers'), 'w') as handle:
            json.dump({**ANSWERS, **answers}, handle)

    def _calls(self, tool):
        result = [call[1:] for call in self._all_calls() if call[0] == tool]
        return result

    def _all_calls(self):
        result = [[entry['tool']] + entry['args'] for entry in self._log()]
        return result

    def _log(self):
        log = join(self.work, 'tools', 'log')
        if not exists(log):
            return []
        with open(log) as handle:
            result = [json.loads(line) for line in handle]
        return result

    def _clear_log(self):
        log = join(self.work, 'tools', 'log')
        if exists(log):
            os.remove(log)


class SignMacAppTest(Fixture):

    def test_everything_is_signed_inside_out_and_shipped_in_a_notarised_image(self):
        out = self._run(self._bundle())
        self.assertEqual(0, out.status)
        self.assertTrue(exists(out.dmg))
        signed = self._signed()
        self.assertEqual(SIGNED, {path for path, _ in signed if path != 'image'})
        self.assertEqual('image', signed[-1][0])
        order = [path for path, _ in signed[:-1]]
        self.assertEqual('', order[-1], 'the app was not the last thing in it to be signed')
        for i, earlier in enumerate(order):
            for later in order[i + 1:]:
                self.assertFalse(_contains(earlier, later), f'{earlier} was signed before {later}, which it contains')
        self.assertEqual({'', HELPER}, {path for path, entitled in signed if entitled})

    def test_every_signature_has_the_hardened_runtime_and_a_secure_timestamp(self):
        self._run(self._bundle())
        for call in self._signing():
            self.assertIn('--timestamp', call)
            self.assertEqual(CREDENTIALS['SIGN_IDENTITY'], call[call.index('--sign') + 1])
            if not call[-1].endswith('.dmg'):
                self.assertEqual('runtime', call[call.index('--options') + 1])
            self.assertNotIn('--deep', call)

    def test_the_app_is_notarised_stapled_and_assessed_before_the_image_is_made(self):
        self._run(self._bundle())
        steps = [_step(call) for call in self._all_calls()]
        expected = ['ditto', 'notarytool submit', 'stapler staple', 'stapler validate', 'spctl exec',
                    'hdiutil', 'codesign image', 'notarytool submit', 'stapler staple', 'stapler validate',
                    'spctl open']
        self.assertEqual(expected, [step for step in steps if step not in ('codesign', 'sandbox-exec')])

    def test_the_image_holds_the_app_the_licences_and_a_link_to_applications(self):
        out = self._run(self._bundle())
        with open(out.dmg) as handle:
            links = json.load(handle)
        expected = {APP: None, 'LICENSE': None, 'LICENSES.chromium.html': None, 'Applications': '/Applications'}
        self.assertEqual(expected, links)

    def test_stapling_is_tried_again_after_a_pause(self):
        self._answer(staple_failures=2)
        out = self._run(self._bundle())
        self.assertEqual(0, out.status)
        self.assertEqual([30, 30], self.pauses)

    def test_stapling_that_keeps_failing_stops_the_run(self):
        self._answer(staple_failures=3)
        out = self._run(self._bundle())
        self.assertEqual(1, out.status)
        self.assertFalse(exists(out.dmg))
        self.assertEqual([], self._calls('hdiutil'))

    def test_a_submission_that_is_not_accepted_stops_the_run_with_the_service_log(self):
        self._answer(status='Invalid')
        out = self._run(self._bundle())
        self.assertEqual(1, out.status)
        self.assertIn(['notarytool', 'log', 'submission'], [call[:3] for call in self._calls('xcrun')])
        self.assertEqual([], [call for call in self._calls('xcrun') if call[0] == 'stapler'])

    def test_what_the_service_log_quotes_cannot_pass_for_a_line_of_output_or_drive_the_terminal(self):
        self._answer(status='Invalid', log='issue in a\n::error::forged\x1b]0;title\x07\x7f\x9b\u202e\u200b\n')
        out = self._run(self._bundle())
        self.assertEqual(1, out.status)
        self.assertIn('forged', out.errors)
        for character in '\x1b\x07\x7f\x9b\u202e\u200b':
            self.assertNotIn(character, out.errors)
        lines = out.errors.splitlines()
        self.assertTrue(lines)
        for line in lines:
            self.assertTrue(line.startswith('sign-mac-app: '), line)

    def test_an_app_accepted_from_any_source_but_notarisation_is_refused(self):
        self._answer(spctl='accepted\nsource=Apple System')
        out = self._run(self._bundle())
        self.assertEqual(1, out.status)
        self.assertEqual([], self._calls('hdiutil'))

    def test_only_notarytool_is_given_the_password(self):
        self._run(self._bundle())
        given = [call[:3] for call in self._all_calls() if CREDENTIALS['APPLE_ID_PASSWORD'] in call]
        self.assertEqual([['xcrun', 'notarytool', 'submit']] * 2, given)

    def test_no_tool_gets_the_credentials_or_the_rest_of_the_environment(self):
        planted = {**CREDENTIALS, 'SIGN_MAC_APP_SELFTEST': 'something else'}
        for name, value in planted.items():
            os.environ[name] = value
            self.addCleanup(os.environ.pop, name)
        self._run(self._bundle(), os.environ)
        environments = [entry['environ'] for entry in self._log()]
        self.assertEqual(len(self._all_calls()), len(environments))
        for environ in environments:
            self.assertEqual(set(), set(planted) & set(environ))
            self.assertEqual('/usr/bin:/bin:/usr/sbin:/sbin', environ['PATH'])
            self.assertEqual(os.environ.get('HOME'), environ.get('HOME'))

    def test_every_signature_is_made_where_only_the_working_directory_can_be_written(self):
        self._run(self._bundle())
        jailed = self._calls('sandbox-exec')
        self.assertEqual(self._signing(), [call[5:] for call in jailed])
        for call in jailed:
            work = call[1][len('WORK='):]
            self.assertEqual(['-D', f'WORK={work}', '-p', self.script.JAIL, self.tools['codesign']], call[:5])
            self.assertTrue(work.startswith('/'), work)
            self.assertTrue(realpath(call[-1]).startswith(work + '/'), f'{call[-1]} is not in {work}')

    def test_a_signature_over_an_executable_outside_what_was_signed_is_refused(self):
        self._answer(executable=join(self.work, 'outside'))
        out = self._run(self._bundle())
        self.assertEqual(1, out.status)
        self.assertEqual(1, len(self._signing()), 'signing went on after the first such signature')
        self.assertEqual([], self._calls('ditto'))

    # The fixture has a directory whose name is too long for a tar header, as Electron's bundle
    # has, and each format spells such a name out in a way of its own.
    def test_a_tar_in_any_of_the_formats_tar_writes_is_taken(self):
        formats = {'ustar': tarfile.USTAR_FORMAT, 'gnu': tarfile.GNU_FORMAT, 'pax': tarfile.PAX_FORMAT}
        for name, tar_format in formats.items():
            with self.subTest(name):
                root = join(self.work, name, ROOT)
                self._tree(root)
                out = self._run(_tar_of(root, join(self.work, f'{name}.tar'), tar_format))
                self.assertEqual(0, out.status, out.errors)

    def test_a_bundle_that_is_not_the_packaged_layout_is_refused_before_anything_is_signed(self):
        cases = {
            'an absolute link': lambda root: symlink('/etc', join(root, APP, 'Contents/Resources/etc')),
            'a link up the tree': lambda root: symlink('../../..', join(root, APP, 'Contents/Resources/up')),
            'a file beside the app': lambda root: open(join(root, 'extra'), 'w').close(),
            'no licence': lambda root: os.remove(join(root, 'LICENSE')),
            'the app as a link': lambda root: _replace(join(root, APP), link_to='Applications'),
            'a licence as a link': lambda root: _replace(join(root, 'LICENSE'), link_to='Applications'),
            'a licence as a directory': lambda root: _replace(join(root, 'LICENSE')),
        }
        for case, change in cases.items():
            with self.subTest(case):
                self._clear_log()
                out = self._run(self._bundle(change, name=case.replace(' ', '-')))
                self.assertEqual(1, out.status)
                self.assertEqual([], self._all_calls())

    def test_a_tar_with_more_than_the_bundle_is_refused(self):
        out = self._run(self._bundle_and(_member('other')))
        self.assertEqual(1, out.status)
        self.assertEqual([], self._all_calls())

    def test_a_tar_that_is_one_file_and_no_directory_is_refused(self):
        bundle = join(self.work, 'file.tar')
        with open_tar(bundle, 'w') as tar:
            tar.addfile(*_member(ROOT))
        out = self._run(bundle)
        self.assertEqual(1, out.status)
        self.assertIn('is not a directory', out.errors)

    def test_a_member_that_could_reach_out_of_the_bundle_is_refused_before_anything_is_signed(self):
        escaped = join(self.work, 'escaped')
        cases = {
            'a hard link': [_member(f'{RESOURCES}/hard', tarfile.LNKTYPE, link=f'{ROOT}/LICENSE')],
            'a named pipe': [_member(f'{RESOURCES}/pipe', tarfile.FIFOTYPE)],
            'a device': [_member(f'{RESOURCES}/device', tarfile.CHRTYPE)],
            'a name that leads up': [_member(f'{RESOURCES}/../../../../../escaped')],
            'an absolute name': [_member(escaped)],
            'a name with a line break': [_member(f'{RESOURCES}/a\nb')],
            'a link that leads up further in': [_member(f'{RESOURCES}/up', tarfile.SYMTYPE, link='a/../../b')],
            'a file under a link': [_member(f'{RESOURCES}/alias', tarfile.SYMTYPE, link='.'),
                                    _member(f'{RESOURCES}/alias/file')],
            'a file that is there already': [_member(f'{ROOT}/LICENSE')],
            'a file before its directory': [_member(f'{RESOURCES}/new/file')],
            'a link in a directory that cannot be listed': [
                _member(f'{RESOURCES}/hidden', tarfile.DIRTYPE, mode=0o300),
                _member(f'{RESOURCES}/hidden/out', tarfile.SYMTYPE, link='/etc')],
        }
        for case, members in cases.items():
            with self.subTest(case):
                self._clear_log()
                out = self._run(self._bundle_and(*members, name=case.replace(' ', '-')))
                self.assertEqual(1, out.status)
                self.assertEqual([], self._all_calls())
                self.assertFalse(exists(escaped))

    def test_only_a_plain_tar_is_read_and_no_program_is_started_to_read_it(self):
        on_path = join(self.work, 'on-path')
        for name in ('gzip', 'grzip', 'lrzip', 'lz4', 'lzop', 'zstd'):
            _program(join(on_path, name), ON_PATH)
        self.addCleanup(os.environ.__setitem__, 'PATH', os.environ['PATH'])
        os.environ['PATH'] = on_path + os.pathsep + os.environ['PATH']
        with open(self._bundle(), 'rb') as handle:
            plain = handle.read()
        with ZipFile(join(self.work, 'zip'), 'w') as archive:
            archive.writestr(f'{ROOT}/LICENSE', 'text')
        with open(join(self.work, 'zip'), 'rb') as handle:
            zipped = handle.read()
        cases = {
            'a gzipped tar': compress(plain),
            'a zip': zipped,
            'what starts as zstd does': bytes.fromhex('28b52ffd') + plain,
            'what starts as lrzip does': b'LRZI\x00\x06' + plain,
        }
        for case, content in cases.items():
            with self.subTest(case):
                self._clear_log()
                bundle = join(self.work, case.replace(' ', '-') + '.tar')
                _write(bundle, content)
                out = self._run(bundle)
                self.assertEqual(1, out.status)
                self.assertEqual([], self._all_calls())
                self.assertFalse(exists(join(on_path, 'ran')))

    def test_what_is_unpacked_gets_a_mode_chosen_by_the_script(self):
        members = [_member('d', tarfile.DIRTYPE, mode=0o300), _member('d/setuid', mode=0o4755),
                   _member('d/unreadable', mode=0o000), _member('d/writable', mode=0o666)]
        archive = join(self.work, 'modes.tar')
        with open_tar(archive, 'w') as tar:
            for member, content in members:
                tar.addfile(member, content)
        unpacked = join(self.work, 'unpacked')
        makedirs(unpacked)
        self.script._extract(archive, unpacked)
        modes = {member.name: oct(S_IMODE(lstat(join(unpacked, member.name)).st_mode)) for member, _ in members}
        expected = {'d': '0o755', 'd/setuid': '0o755', 'd/unreadable': '0o644', 'd/writable': '0o644'}
        self.assertEqual(expected, modes)

    # Python 3.9 cleaned a temporary directory up by changing the mode of what a link in a
    # directory it could not write pointed to.
    def test_refusing_a_tar_changes_nothing_outside_it(self):
        outside = join(self.work, 'outside')
        _write(outside, b'not for the script to touch')
        chmod(outside, 0o644)
        out = self._run(self._bundle_and(_member(f'{RESOURCES}/locked', tarfile.DIRTYPE, mode=0o500),
                                         _member(f'{RESOURCES}/locked/link', tarfile.SYMTYPE, link=outside)))
        self.assertEqual(1, out.status)
        self.assertEqual('0o644', oct(S_IMODE(lstat(outside).st_mode)))

    def test_what_a_tar_names_cannot_pass_for_a_line_of_output_or_drive_the_terminal(self):
        target = '/etc\n::error::forged\x1b]0;title\x07'
        out = self._run(self._bundle_and(_member(f'{RESOURCES}/link', tarfile.SYMTYPE, link=target)))
        self.assertEqual(1, out.status)
        self.assertNotIn('\x1b', out.errors)
        self.assertNotIn('\x07', out.errors)
        lines = out.errors.splitlines()
        self.assertTrue(lines)
        for line in lines:
            self.assertTrue(line.startswith('sign-mac-app: '), line)

    # On a Mac, every file the fixture writes has an extended attribute, for which tar adds a
    # member unless it is told not to. Elsewhere, the tar is one that GNU tar wrote. The fixture
    # stands in for the bundles, which -o keeps make from building.
    def test_the_tars_that_make_writes_are_ones_the_script_takes(self):
        for electron in ('arm64', 'x64'):
            self._tree(join(self.work, 'ui/dist', f'Brave Bot-darwin-{electron}'))
        makefile = join(dirname(HERE), 'Makefile')
        made = run(['make', '--no-print-directory', '-f', makefile, '-o', 'app-bundles', 'app-tars'],
                   cwd=self.work, capture_output=True, text=True)
        self.assertEqual(0, made.returncode, made.stderr)
        for arch in ('arm64', 'amd64'):
            with self.subTest(arch):
                out = self._run(join(self.work, 'ui/dist', f'bravebot-app-darwin-{arch}.tar'))
                self.assertEqual(0, out.status, out.errors)

    def test_nothing_runs_without_every_credential(self):
        bundle = self._bundle()
        for name in CREDENTIALS:
            with self.subTest(name):
                self._clear_log()
                credentials = dict(CREDENTIALS)
                del credentials[name]
                out = self._run(bundle, credentials)
                self.assertEqual(1, out.status)
                self.assertEqual([], self._all_calls())

    def _bundle(self, change=None, name='bundle'):
        root = join(self.work, name, ROOT)
        self._tree(root)
        if change:
            change(root)
        result = _tar_of(root, join(self.work, f'{name}.tar'))
        return result

    def _tree(self, root):
        app = join(root, APP)
        for path in SIGNED - {'', FRAMEWORK, HELPER, SQUIRREL}:
            _write(join(app, path), MACH_O)
        for path in ('Contents/Info.plist', 'Contents/Resources/app.asar', f'{FRAMEWORK}/Versions/A/Resources/Info.plist'):
            _write(join(app, path), b'not code')
        for framework, binary in ((FRAMEWORK, 'Electron Framework'), (SQUIRREL, 'Squirrel')):
            symlink('A', join(app, framework, 'Versions/Current'))
            symlink(f'Versions/Current/{binary}', join(app, framework, binary))
        for name_beside in ('LICENSE', 'LICENSES.chromium.html', 'version'):
            _write(join(root, name_beside), b'text')

    # The fixture's bundle, followed by members that no packager writes.
    def _bundle_and(self, *members, name='bundle'):
        result = self._bundle(name=name)
        with open_tar(result, 'a') as tar:
            for member, content in members:
                tar.addfile(member, content)
        return result

    # The arguments of each codesign call that signs.
    def _signing(self):
        result = [call for call in self._calls('codesign') if '--sign' in call]
        return result

    # Each codesign call that signs, as the path it signs relative to the app, or `image` for the
    # disk image, with whether it was given entitlements.
    def _signed(self):
        result = []
        for call in self._signing():
            path = call[-1]
            if path.endswith('.dmg'):
                result.append(('image', '--entitlements' in call))
                continue
            relative = path.split(f'/{APP}', 1)[1].lstrip('/')
            result.append((relative, '--entitlements' in call))
        return result


@skipUnless(exists(REAL_SANDBOX_EXEC) and exists(REAL_MACH_O), 'needs the codesign and sandbox-exec of a Mac')
class RealCodesignTest(Fixture):

    def setUp(self):
        super().setUp()
        self.tools['sandbox-exec'] = REAL_SANDBOX_EXEC
        self.tools['codesign'] = _program(join(self.work, 'ad-hoc-codesign'), AD_HOC_CODESIGN)
        with open(REAL_MACH_O, 'rb') as handle:
            self.mach_o = handle.read()

    def test_an_ordinary_bundle_is_signed_and_shipped(self):
        out = self._run(self._bundle('ordinary'))
        self.assertEqual(0, out.status, out.errors)
        self.assertTrue(exists(out.dmg))

    def test_a_program_outside_the_bundle_that_an_info_plist_names_is_not_signed(self):
        outside = join(self.work, 'outside-program')
        _write(outside, self.mach_o)
        cases = {
            'by its absolute path': {'CFBundleExecutable': outside},
            'by a path that leads up': {'CFBundleExecutable': _up_to(outside)},
            'under the key for one platform': {'CFBundleExecutable': 'X', 'CFBundleExecutable-macos': outside},
        }
        for case, keys in cases.items():
            with self.subTest(case):
                self._clear_log()
                out = self._run(self._bundle(case.replace(' ', '-'), framework=keys))
                self.assertEqual(1, out.status)
                with open(outside, 'rb') as handle:
                    self.assertEqual(self.mach_o, handle.read(), 'the program outside the bundle was signed')
                self.assertEqual([], self._calls('ditto'))

    def test_a_file_outside_the_bundle_leaves_no_hashes_in_a_signature_that_ships(self):
        outside = join(self.work, 'outside-secret')
        _write(outside, b'password=hunter2\n')
        cases = {
            'named as the executable': {'CFBundleExecutable': outside},
            'named as the main page': {'MainHTML': _up_to(outside)},
        }
        for case, keys in cases.items():
            with self.subTest(case):
                self._clear_log()
                out = self._run(self._bundle(case.replace(' ', '-'), app=keys))
                self.assertEqual(1, out.status)
                self.assertEqual([], self._calls('ditto'), 'the app was zipped for the notary service')

    # An app with a real executable, which the real codesign can sign. With `app`, it has none,
    # and its Info.plist says that instead. `framework` is what the Info.plist of a framework in it
    # says.
    def _bundle(self, name, app=None, framework=None):
        root = join(self.work, name, ROOT)
        contents = join(root, APP, 'Contents')
        if not app:
            _write(join(contents, 'MacOS/Brave Bot'), self.mach_o)
            chmod(join(contents, 'MacOS/Brave Bot'), 0o755)
        _write(join(contents, 'Info.plist'), _info(app or {'CFBundleExecutable': 'Brave Bot'}, 'APPL'))
        if framework:
            in_framework = join(contents, 'Frameworks/X.framework')
            _write(join(in_framework, 'Versions/A/Resources/Info.plist'), _info(framework, 'FMWK'))
            symlink('A', join(in_framework, 'Versions/Current'))
            symlink('Versions/Current/Resources', join(in_framework, 'Resources'))
        for name_beside in ('LICENSE', 'LICENSES.chromium.html'):
            _write(join(root, name_beside), b'text')
        result = _tar_of(root, join(self.work, f'{name}.tar'))
        return result


class Out:

    def __init__(self, dmg):
        self.dmg = dmg
        self.status = None
        self.errors = None


def _load_script():
    spec = spec_from_file_location('sign_mac_app', join(HERE, 'sign-mac-app.py'))
    result = module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


def _stand_ins(directory):
    result = {}
    for name in ('codesign', 'ditto', 'hdiutil', 'sandbox-exec', 'spctl', 'xcrun'):
        result[name] = _program(join(directory, name), STAND_IN)
    return result


def _program(path, source):
    _write(path, source.format(python=sys.executable).encode())
    chmod(path, 0o755)
    return path


def _write(path, content):
    makedirs(dirname(path), exist_ok=True)
    with open(path, 'wb') as handle:
        handle.write(content)


def _tar_of(root, path, tar_format=tarfile.PAX_FORMAT):
    with open_tar(path, 'w', format=tar_format) as tar:
        tar.add(root, arcname=ROOT)
    return path


# A member of a tar and its content, as TarFile.addfile takes them.
def _member(name, kind=tarfile.REGTYPE, link='', mode=0o644):
    result = TarInfo(name)
    result.type = kind
    result.linkname = link
    result.mode = mode
    return result, BytesIO()


# Puts a link, or else an empty directory, where the bundle has the app or a licence.
def _replace(path, link_to=None):
    if isdir(path):
        rmtree(path)
    else:
        os.remove(path)
    if link_to:
        symlink(link_to, path)
    else:
        makedirs(path)


def _info(keys, kind):
    result = dumps({'CFBundleIdentifier': 'com.example.selftest', 'CFBundlePackageType': kind, **keys})
    return result


# A relative path that reaches an absolute one from any directory, by leading up to the root first.
def _up_to(path):
    result = '../' * 40 + path.lstrip('/')
    return result


# Paths are relative to the app, so the app itself is '' and contains every other path.
def _contains(outer, inner):
    if outer == '':
        return inner != ''
    return inner.startswith(outer + '/')


def _step(call):
    name, args = call[0], call[1:]
    if name == 'xcrun':
        return ' '.join(args[:2])
    if name == 'spctl':
        return 'spctl ' + args[args.index('-t') + 1]
    if name == 'codesign' and '--sign' in args and args[-1].endswith('.dmg'):
        return 'codesign image'
    return name


if __name__ == '__main__':
    main()
