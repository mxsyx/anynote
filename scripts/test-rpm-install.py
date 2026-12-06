#!/usr/bin/env python3
"""Install a candidate in a disposable Fedora container, never on the host."""
import argparse
import json
from pathlib import Path

from release import native as n


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('candidate', type=Path)
    args = parser.parse_args()
    if not (Path('/.dockerenv').exists() or Path('/run/.containerenv').exists()):
        raise SystemExit('Run this test only inside a disposable Fedora container')
    candidate = args.candidate.resolve()
    metadata = json.loads((candidate / 'candidate.json').read_text())
    package = candidate / metadata['artifact']['name']
    if package.parent != candidate or package.suffix != '.rpm' or n.digest(package) != metadata['artifact']['sha256']:
        raise ValueError('candidate RPM identity mismatch')
    manifest = candidate / ('Anynote' + n.MANIFEST)
    if n.digest(manifest) != metadata['payload_manifest_sha256']:
        raise ValueError('candidate manifest mismatch')
    report = json.loads(manifest.read_text())
    n.run(['dnf', '-y', '--setopt=localpkg_gpgcheck=0', 'install', package])
    n.run(['rpm', '-V', 'anynote'])
    health = n.health(Path('/'), report)
    launcher = json.loads(n.run(['anynote-desktop', '--release-check'], capture_output=True, text=True).stdout)
    if launcher != health:
        raise ValueError('installed launcher health mismatch')
    data = Path.home() / 'Documents/Anynote/rpm-test-sentinel'
    data.parent.mkdir(parents=True, exist_ok=True)
    with data.open('x') as stream:
        stream.write('user notes must survive package removal\n')
    digest = n.digest(data)
    n.run(['dnf', '-y', '--setopt=localpkg_gpgcheck=0', 'reinstall', package])
    n.run(['rpm', '-V', 'anynote'])
    n.health(Path('/'), report)
    n.run(['dnf', '-y', 'remove', 'anynote'])
    if Path('/usr/bin/anynote-desktop').exists() or Path('/usr/lib/anynote').exists() or n.digest(data) != digest:
        raise ValueError('RPM removal did not preserve the installation boundary')
    result = {'install': 'passed', 'health': health, 'reinstall': 'passed',
              'uninstall': 'passed', 'user_data': 'unchanged', 'artifact_sha256': n.digest(package)}
    (candidate / 'rpm-install-tests.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
