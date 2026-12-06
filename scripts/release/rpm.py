"""RPM packaging of the verified Linux payload."""
from pathlib import Path
import shutil
import tarfile
import tempfile

from . import native as n


def prepare_layout(payload):
    _, resources = n.locations(payload, 'linux-x64')
    launcher = payload / 'usr/bin/anynote-desktop'
    launcher.parent.mkdir(parents=True)
    launcher.write_text('#!/bin/sh\nexec /usr/lib/anynote/anynote-desktop "$@"\n')
    launcher.chmod(0o755)
    desktop = payload / 'usr/share/applications/app.anynote.desktop.desktop'
    desktop.parent.mkdir(parents=True)
    desktop.write_text('[Desktop Entry]\nType=Application\nName=Anynote\nExec=anynote-desktop\n'
                       'Icon=anynote\nCategories=Office;\nStartupWMClass=app.anynote.desktop\n')
    icon = payload / 'usr/share/icons/hicolor/128x128/apps/anynote.png'
    icon.parent.mkdir(parents=True)
    shutil.copyfile(n.ROOT / 'apps/browser-extension/public/icons/icon128.png', icon)
    shutil.copyfile(n.ROOT / 'apps/browser-extension/public/icons/LICENSE-lucide', resources / 'licenses/LICENSE-app-icon')


def build(payload, output, report):
    version = report['version'].replace('-', '~', 1).replace('-', '.')
    arch = n.CONFIG['targets'][report['target']]['arch']
    artifact = output / f'anynote-{version}-1.{arch}.rpm'
    with tempfile.TemporaryDirectory(prefix='rpm-build.', dir=output) as temporary:
        root = Path(temporary)
        for directory in ('BUILD', 'BUILDROOT', 'RPMS', 'SOURCES', 'SPECS', 'SRPMS', 'TMP'):
            (root / directory).mkdir()
        with tarfile.open(root / 'SOURCES/payload.tar', 'w') as archive:
            archive.add(payload, arcname='payload')
        n.run(['rpmbuild', '-bb', '--define', f'_topdir {root}',
               '--define', f'_tmppath {root / "TMP"}',
               '--define', f'anynote_version {version}', '--target', arch,
               n.ROOT / 'apps/desktop-rust/native/anynote.spec'])
        packages = list((root / 'RPMS').rglob('*.rpm'))
        if len(packages) != 1:
            raise ValueError('expected exactly one native RPM')
        shutil.move(packages[0], artifact)
        identity = n.run(['rpm', '-qp', '--queryformat', '%{NAME} %{VERSION} %{RELEASE} %{ARCH}', artifact],
                         capture_output=True, text=True).stdout
        if identity != f'anynote {version} 1 {arch}':
            raise ValueError('RPM identity mismatch')
        extracted = root / 'extracted'
        extracted.mkdir()
        with (root / 'payload.cpio').open('w+b') as archive:
            n.run(['rpm2cpio', artifact], stdout=archive)
            archive.seek(0)
            n.run(['cpio', '-idm', '--quiet', '--no-absolute-filenames'], stdin=archive, cwd=extracted)
        n.verify(extracted, report['target'], report)
        n.health(extracted, report)
    return artifact
