#!/usr/bin/env python3
"""Build real RPMs from a small native fixture and check their installation contract."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from release import native as n
from release import rpm


class RpmTests(unittest.TestCase):
    def test_payload_round_trip_dependencies_and_prerelease_ordering(self):
        root = n.ROOT / 'tmp/tests/linux-rpm'
        root.mkdir(parents=True, exist_ok=True)
        for version in (n.version(), '0.1.0-rc.1'):
            with self.subTest(version=version), tempfile.TemporaryDirectory(dir=root) as temporary:
                output = Path(temporary)
                payload = output / 'Anynote'
                binary, resources = n.locations(payload, 'linux-x64')
                (resources / 'licenses').mkdir(parents=True)
                (resources / 'licenses/LICENSE').write_text('fixture notice\n')
                health = {'version': version, 'appId': n.CONFIG['app_id'], 'os': 'linux', 'arch': 'x86_64',
                          'notebookSchema': n.CONFIG['notebook_schema'], 'font': 'passed',
                          'pdfViewer': 'system-webview', 'whiteboard': 'passed'}
                source = output / 'probe.c'
                source.write_text('#include <stdio.h>\nint main(void) { puts(' + json.dumps(json.dumps(health)) + '); return 0; }\n')
                n.run(['cc', source, '-o', binary])
                rpm.prepare_layout(payload)
                with patch.object(n, 'version', return_value=version):
                    report = n.seal(payload, 'linux-x64', 'release')
                package = rpm.build(payload, output, report)
                requirements = n.run(['rpm', '-qpR', package], capture_output=True, text=True).stdout
                self.assertIn('libc.so.6', requirements)
                self.assertIn('libwebkit2gtk-4.1.so.0()(64bit)', requirements)
                self.assertIn('libvulkan.so.1()(64bit)', requirements)
                files = n.run(['rpm', '-qpl', package], capture_output=True, text=True).stdout.splitlines()
                for path in ('/usr/bin/anynote-desktop', '/usr/lib/anynote/anynote-desktop',
                             '/usr/lib/anynote/licenses/LICENSE', '/usr/share/applications/app.anynote.desktop.desktop',
                             '/usr/share/mime/packages/app.anynote.desktop.xml',
                             '/usr/share/icons/hicolor/128x128/apps/anynote.png'):
                    self.assertIn(path, files)
                self.assertTrue(all(path.startswith('/usr/') for path in files))
                scripts = n.run(['rpm', '-qp', '--scripts', package], capture_output=True, text=True).stdout
                self.assertEqual(scripts, '')
                if '-' in version:
                    self.assertIn('0.1.0~rc.1', package.name)
                self.assertFalse(list(output.glob('rpm-build.*')))


if __name__ == '__main__':
    unittest.main()
