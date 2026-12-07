#!/usr/bin/env python3
"""Failure-path regressions for native payloads and manual directory upgrades."""
import copy
import importlib.util
import json
import os
import plistlib
import xml.etree.ElementTree as ET
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from release import native as n
from release import rpm


spec = importlib.util.spec_from_file_location('rust_release', Path(__file__).with_name('rust-release.py'))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


class BuildOutputTests(unittest.TestCase):
    def setUp(self):
        root = n.ROOT / 'tmp/tests/release'
        root.mkdir(parents=True, exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(dir=root)
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)

    def test_capture_file_associations(self):
        info = plistlib.loads(plistlib.dumps(release.mac_info('0.1.0', 'anynote-desktop')))
        document = info['CFBundleDocumentTypes'][0]
        declaration = info['UTExportedTypeDeclarations'][0]
        self.assertEqual(document['LSItemContentTypes'], [declaration['UTTypeIdentifier']])
        self.assertEqual(document['CFBundleTypeRole'], 'Viewer')
        self.assertEqual(declaration['UTTypeTagSpecification']['public.filename-extension'], ['anyclip'])
        mime_type = declaration['UTTypeTagSpecification']['public.mime-type']
        rpm.prepare_layout(self.root)
        desktop = (self.root / 'usr/share/applications/app.anynote.desktop.desktop').read_text()
        self.assertIn('Exec=anynote-desktop -- %F\n', desktop)
        self.assertIn(f'MimeType={mime_type};\n', desktop)
        mime = ET.parse(self.root / 'usr/share/mime/packages/app.anynote.desktop.xml')
        namespace = {'m': 'http://www.freedesktop.org/standards/shared-mime-info'}
        declaration = mime.find('m:mime-type', namespace)
        self.assertEqual(declaration.attrib['type'], mime_type)
        self.assertEqual(declaration.find('m:glob', namespace).attrib['pattern'], '*.anyclip')

    def test_default_output_replaces_previous_artifacts(self):
        with patch.object(n, 'ROOT', self.root), patch.object(release, 'build') as build:
            with patch('sys.argv', ['rust-release.py', 'build', '--dir']):
                release.main()
            output = build.call_args.args[0].output
            self.assertEqual(output, self.root / 'targets')
            release.prepare_output(output)
            (output / 'Anynote/usr/lib/anynote').mkdir(parents=True)
            (output / 'Anynote/usr/lib/anynote/anynote-desktop').write_text('old binary')
            (output / 'old.rpm').write_text('old installer')
            (output / 'candidate.json').write_text('old report')
            sibling = self.root / 'keep'
            sibling.write_text('unrelated')
            release.prepare_output(output)
            self.assertEqual(list(output.iterdir()), [])
            self.assertEqual(sibling.read_text(), 'unrelated')

    def test_custom_output_does_not_delete_existing_files(self):
        output = self.root / 'custom'
        with patch.object(n, 'ROOT', self.root):
            release.prepare_output(output)
            (output / 'keep').write_text('retained')
            with self.assertRaises(FileExistsError):
                release.prepare_output(output)
            self.assertEqual((output / 'keep').read_text(), 'retained')

    def test_default_output_symlink_does_not_delete_destination(self):
        destination = self.root / 'data'
        destination.mkdir()
        (destination / 'keep').write_text('retained')
        output = self.root / 'targets'
        output.symlink_to(destination, target_is_directory=True)
        with patch.object(n, 'ROOT', self.root):
            with self.assertRaises(OSError):
                release.prepare_output(output)
        self.assertEqual((destination / 'keep').read_text(), 'retained')
        self.assertTrue(output.is_symlink())


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        root = n.ROOT / 'tmp/tests/release'
        root.mkdir(parents=True, exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(dir=root)
        self.root = Path(self.temp.name)
        self.payload = self.root / 'source'
        self.binary, self.resources = n.locations(self.payload, 'linux-x64')
        self.binary.parent.mkdir(parents=True)
        header = bytearray(64)
        header[:6] = b'\x7fELF\x02\x01'
        struct.pack_into('<H', header, 18, 62)
        self.binary.write_bytes(header)
        self.binary.chmod(0o755)
        (self.resources / 'LICENSE').write_text('test notice')
        self.report = n.seal(self.payload, 'linux-x64', 'dev')
        self.destination = self.root / 'installed'

    def tearDown(self):
        self.temp.cleanup()

    def test_payload_integrity_and_abi(self):
        n.verify(self.payload)
        with self.binary.open('ab') as stream:
            stream.write(b'tampered')
        with self.assertRaisesRegex(ValueError, 'mismatch'):
            n.verify(self.payload)

    def test_wrong_architecture_and_schema(self):
        with self.assertRaisesRegex(ValueError, 'wrong target'):
            n.verify(self.payload, 'mac-arm64')
        report = copy.deepcopy(self.report)
        report['notebook_schema'] = 999
        with self.assertRaisesRegex(ValueError, 'schema'):
            n.verify(self.payload, report=report)
        self.binary.write_bytes(b'not a binary')
        with self.assertRaisesRegex(ValueError, 'native executable'):
            n.verify(self.payload)

    def test_old_host_added_file_and_symlink_rejected(self):
        for name in ['electron', 'node', 'app.asar', 'quickjs.so']:
            path = self.resources / name
            path.write_bytes(b'not allowed')
            with self.assertRaisesRegex(ValueError, 'old host'):
                n.verify(self.payload)
            path.unlink()
        path = self.resources / 'extra'
        path.write_text('extra')
        with self.assertRaisesRegex(ValueError, 'inventory mismatch'):
            n.verify(self.payload)
        path.unlink()
        path.symlink_to(self.binary)
        with self.assertRaisesRegex(ValueError, 'symlink'):
            n.verify(self.payload)

    def test_credentials_fail_closed(self):
        with self.assertRaisesRegex(ValueError, 'missing signing'):
            n.credentials('mac-arm64', {})

    def test_signature_failure_is_fatal_before_install(self):
        self.destination.mkdir()
        (self.destination / 'old').write_text('retained')
        with patch.object(n, 'verify_signature', side_effect=ValueError('invalid signature')):
            with self.assertRaisesRegex(ValueError, 'signature'):
                n.install(self.payload, self.destination)
        self.assertEqual((self.destination / 'old').read_text(), 'retained')
        self.assertFalse(self.destination.with_name('installed.previous').exists())

    def test_signing_checks_identity_and_notarization_status(self):
        env = {'ANYNOTE_MAC_SIGN_IDENTITY': 'Developer ID Application: Test (ABCDEFGHIJ)',
               'ANYNOTE_MAC_TEAM_ID': 'ABCDEFGHIJ', 'ANYNOTE_NOTARY_PROFILE': 'test'}
        with patch.dict(os.environ, env, clear=True), patch.object(n, 'run') as run:
            n.sign(self.binary, 'mac-arm64')
            self.assertIn('--timestamp', run.call_args_list[0].args[0])
            self.assertIn('anchor apple generic and certificate leaf[subject.OU] = "ABCDEFGHIJ"', run.call_args_list[1].args[0])
            run.return_value = subprocess.CompletedProcess([], 0, '{"status":"Invalid"}')
            with self.assertRaisesRegex(ValueError, 'Accepted'):
                n.notarize(self.binary)
        with patch.dict(os.environ, env, clear=True), patch.object(n, 'run', side_effect=subprocess.CalledProcessError(1, 'codesign')):
            with self.assertRaises(subprocess.CalledProcessError):
                n.sign(self.binary, 'mac-arm64')

    def test_install_upgrade_preserves_previous_and_user_data(self):
        self.destination.mkdir()
        (self.destination / 'old').write_text('retained')
        data = self.root / 'user-data'
        data.mkdir()
        (data / 'notebook').write_text('latest edits')
        n.install(self.payload, self.destination, allow_unsigned=True, check=lambda *_: None)
        self.assertEqual((self.root / 'installed.previous/old').read_text(), 'retained')
        self.assertEqual((data / 'notebook').read_text(), 'latest edits')
        n.verify(self.destination)
        with self.assertRaisesRegex(ValueError, 'previous installation retained'):
            n.install(self.payload, self.destination, allow_unsigned=True, check=lambda *_: None)

    def test_preflight_failure_never_moves_previous(self):
        self.destination.mkdir()
        (self.destination / 'old').write_text('retained')
        def fail(*_):
            raise ValueError('missing runtime')
        with self.assertRaisesRegex(ValueError, 'missing runtime'):
            n.install(self.payload, self.destination, allow_unsigned=True, check=fail)
        self.assertEqual((self.destination / 'old').read_text(), 'retained')
        self.assertFalse(self.root.joinpath('installed.previous').exists())

    def test_post_switch_failure_restores_previous(self):
        self.destination.mkdir()
        (self.destination / 'old').write_text('retained')
        def fail_after_switch(path, _):
            if path == self.destination:
                raise ValueError('startup failed')
        with self.assertRaisesRegex(ValueError, 'startup failed'):
            n.install(self.payload, self.destination, allow_unsigned=True, check=fail_after_switch)
        self.assertEqual((self.destination / 'old').read_text(), 'retained')
        self.assertTrue(n.locations(self.root / 'installed.failed', 'linux-x64')[0].exists())

    def test_post_switch_failure_restores_matching_manifest(self):
        n.install(self.payload, self.destination, allow_unsigned=True, check=lambda *_: None)
        old_manifest = self.destination.with_name(self.destination.name + n.MANIFEST).read_bytes()
        def fail(path, _):
            if path == self.destination:
                raise ValueError('post-switch failure')
        with self.assertRaisesRegex(ValueError, 'post-switch failure'):
            n.install(self.payload, self.destination, allow_unsigned=True, check=fail)
        n.verify(self.destination)
        self.assertEqual(old_manifest, self.destination.with_name(self.destination.name + n.MANIFEST).read_bytes())
        self.assertTrue(self.root.joinpath('installed.failed.manifest.json').exists())

    def test_rename_failure_preserves_old_install(self):
        self.destination.mkdir()
        (self.destination / 'old').write_text('retained')
        with patch.object(Path, 'rename', side_effect=PermissionError('locked')):
            with self.assertRaises(PermissionError):
                n.install(self.payload, self.destination, allow_unsigned=True, check=lambda *_: None)
        self.assertEqual((self.destination / 'old').read_text(), 'retained')

    def test_interrupted_install_lock_is_not_overwritten(self):
        self.root.joinpath('installed.install-lock').mkdir()
        with self.assertRaises(FileExistsError):
            n.install(self.payload, self.destination, allow_unsigned=True, check=lambda *_: None)

    def test_schema_preflight_failure_never_switches(self):
        self.destination.mkdir()
        (self.destination / 'old').write_text('retained')
        with patch.object(n, 'run', side_effect=subprocess.CalledProcessError(1, 'check-notebook')):
            with self.assertRaises(subprocess.CalledProcessError):
                n.install(self.payload, self.destination, allow_unsigned=True, check=lambda *_: None, notebooks=[self.root / 'future'])
        self.assertEqual((self.destination / 'old').read_text(), 'retained')


if __name__ == '__main__':
    unittest.main()
