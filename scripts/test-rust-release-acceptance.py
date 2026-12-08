#!/usr/bin/env python3
"""Prevent incomplete, stale or substituted evidence from becoming reviewable."""
import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
from release import acceptance as a
from release import native as n


class AcceptanceTests(unittest.TestCase):
    def setUp(self):
        root = n.ROOT / 'tmp/tests/release-acceptance'
        root.mkdir(parents=True, exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(dir=root)
        self.root = Path(self.temp.name)
        self.source = {'commit': 'a' * 40, 'tree': 'b' * 40, 'dirty': False, 'cargo_lock_sha256': 'c' * 64}

    def tearDown(self):
        self.temp.cleanup()

    def write(self, name, value):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(value), encoding='utf-8')
        return path

    def candidate(self, target='mac-arm64'):
        cfg = n.CONFIG['targets'][target]
        payload = 'Anynote.app' if target.startswith('mac-') else 'Anynote'
        manifest = self.write(target + '/' + payload + n.MANIFEST, {
            'format': 'anynote.native-payload.v1', 'app_id': n.CONFIG['app_id'], 'version': n.version(),
            'target': target, 'profile': 'release', 'notebook_schema': n.CONFIG['notebook_schema']})
        suffix = '.dmg' if target.startswith('mac-') else '.rpm'
        artifact = self.root / target / ('installer' + suffix)
        artifact.write_bytes(b'synthetic fixture, never real acceptance')
        return self.write(target + '/candidate.json', {
            'format': 'anynote.native-candidate.v1', 'app_id': n.CONFIG['app_id'], 'version': n.version(),
            'target': target, 'source': self.source, 'source_unchanged': True,
            'profile': 'release', 'signature': 'verified', 'ci': {
                'server': 'https://github.com', 'repository': 'fixture/repo', 'run_id': '123', 'attempt': '1',
                'workflow': 'fixture', 'sha': self.source['commit'],
                'runner_os': {'macos': 'macOS', 'linux': 'Linux'}[cfg['os']],
                'runner_arch': {'aarch64': 'ARM64', 'x86_64': 'X64'}[cfg['arch']]},
            'payload_manifest_sha256': n.digest(manifest),
            'artifact': {'name': artifact.name, 'sha256': n.digest(artifact), 'size': artifact.stat().st_size},
            'health': {'version': n.version(), 'appId': n.CONFIG['app_id'], 'os': cfg['os'], 'arch': cfg['arch'],
                       'notebookSchema': n.CONFIG['notebook_schema'], 'font': 'passed', 'pdfViewer': 'system-webview', 'whiteboard': 'passed'},
            'notarizations': [{'subject': s, 'id': s + '-receipt', 'status': 'Accepted'} for s in ['app', 'installer']]})

    def evidence(self, candidates):
        log = self.root / 'log.txt'
        log.write_text('synthetic test report')
        return [{'file': log.name, 'sha256': n.digest(log), 'device': 'test machine', 'corpus': 'test corpus',
                 'command': 'test command', 'result': 'test result', 'reviewer': 'test reviewer',
                 'recorded_at': '2026-11-10T12:00:00+08:00', 'version': n.version(),
                 'commit': self.source['commit'], 'candidate_sha256': [c['sha256'] for c in candidates]}]

    def test_inventory_covers_every_required_boundary(self):
        rows = a.inventory()
        self.assertEqual({r['id'] for r in rows if r['id'].startswith('INV-')},
                         {f'INV-{i:02}' for i in range(1, 25) if i not in (10, 23)})
        self.assertEqual(len([r for r in rows if r['id'].startswith('RM')]), 34)
        self.assertEqual(len(rows), len({r['id'] for r in rows}))
        by_id = {r['id']: r for r in rows}
        self.assertFalse(by_id['F013']['deferable'])
        self.assertTrue(by_id['F032']['deferable'])
        for i in range(22, 31):
            self.assertFalse(by_id[f'F{i:03}']['deferable'])

    def test_empty_bundle_never_passes(self):
        report = a.evaluate(a.template(), self.root)
        self.assertEqual(report['status'], 'blocked')
        self.assertFalse(report['publication_authorized'])
        self.assertTrue(all(r['status'] == 'blocked' for r in report['records']))

    def test_incomplete_release_scope_is_rejected(self):
        scope = self.write('scope.json', {'areas': [{'id': 'RM02', 'title': 'Only one boundary'}]})
        with patch.object(a, 'RELEASE_SCOPE', str(scope)):
            with self.assertRaisesRegex(ValueError, 'release scope incomplete'):
                a.inventory()

    def test_duplicate_missing_and_unknown_ids_rejected(self):
        for change in ('duplicate', 'missing', 'unknown'):
            bundle = a.template()
            if change == 'duplicate':
                bundle['records'].append(bundle['records'][0])
            elif change == 'missing':
                bundle['records'].pop()
            else:
                bundle['records'][0]['id'] = 'invented'
            self.assertIn('duplicate, missing or unknown', a.evaluate(bundle, self.root)['errors'][-1])

    def test_invalid_regression_inventory_is_rejected(self):
        original = a.read_json(n.ROOT / a.INVARIANTS)
        for change in ('duplicate', 'missing', 'unknown', 'retired'):
            entries = copy.deepcopy(original)
            if change == 'duplicate':
                entries.append(entries[0])
            elif change == 'missing':
                entries.pop()
            else:
                entries[0]['id'] = 'INV-10' if change == 'retired' else 'INV-99'
            path = self.write('invariants.json', entries)
            with self.subTest(change=change), patch.object(a, 'INVARIANTS', str(path)):
                with self.assertRaisesRegex(ValueError, 'regression inventory incomplete'):
                    a.inventory()

    def test_candidate_hashes_and_identity(self):
        path = self.candidate()
        self.assertEqual(a.candidate(path)['target'], 'mac-arm64')
        original = a.read_json(path)
        for field, value in [('signature', 'unsigned-candidate'), ('profile', 'dev'), ('source_unchanged', False),
                             ('notarizations', []), ('app_id', 'different'), ('ci', None), ('artifact', None)]:
            data = copy.deepcopy(original)
            data[field] = value
            path.write_text(json.dumps(data))
            with self.subTest(field=field), self.assertRaises((ValueError, TypeError)):
                a.candidate(path)
        path.write_text(json.dumps(original))
        (path.parent / original['artifact']['name']).write_bytes(b'tampered')
        with self.assertRaisesRegex(ValueError, 'installer hash'):
            a.candidate(path)

    def test_dirty_source_wrong_ci_commit_and_architecture(self):
        path = self.candidate()
        original = a.read_json(path)
        for key, value in [('dirty', True), ('sha', 'd' * 40), ('runner_arch', 'X64')]:
            data = copy.deepcopy(original)
            data['source' if key == 'dirty' else 'ci'][key] = value
            path.write_text(json.dumps(data))
            with self.subTest(key=key), self.assertRaises(ValueError):
                a.candidate(path)

    def test_mixed_candidate_commits_and_duplicate_targets(self):
        paths = [self.candidate(t) for t in n.CONFIG['targets']]
        bundle = a.template()
        bundle['candidates'] = [str(p.relative_to(self.root)) for p in paths]
        data = a.read_json(paths[0])
        data['source']['commit'] = data['ci']['sha'] = 'd' * 40
        paths[0].write_text(json.dumps(data))
        self.assertIn('candidates do not share', a.evaluate(bundle, self.root)['errors'][0])
        bundle['candidates'].append(bundle['candidates'][0])
        self.assertIn('exactly one final candidate', a.evaluate(bundle, self.root)['errors'][0])

    def test_missing_metadata_stale_log_and_wrong_candidate_are_rejected(self):
        candidates = [a.candidate(self.candidate(t)) for t in n.CONFIG['targets']]
        evidence = self.evidence(candidates)
        a.validate_evidence(evidence, self.root, candidates)
        for key, value in [('candidate_sha256', ['0' * 64]), ('commit', '0' * 40), ('sha256', '0' * 64),
                           ('device', ''), ('corpus', ''), ('command', ''), ('reviewer', ''), ('result', ''),
                           ('recorded_at', '2026-11-10T12:00:00'), ('file', '../escape')]:
            modified = copy.deepcopy(evidence)
            modified[0][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                a.validate_evidence(modified, self.root, candidates)

    def test_evidence_cannot_traverse_symlink(self):
        (self.root / 'link').symlink_to(n.ROOT, target_is_directory=True)
        with self.assertRaises(ValueError):
            a.relative_file(self.root, 'link/Cargo.toml')

    def test_complete_evidence_requires_review_and_required_checks_cannot_be_deferred(self):
        candidates = [a.candidate(self.candidate(t)) for t in n.CONFIG['targets']]
        bundle = a.template()
        bundle['candidates'] = [c['target'] + '/candidate.json' for c in candidates]
        for row in bundle['records']:
            row['status'] = 'passed'
            row['evidence'] = self.evidence([c for c in candidates if 'target' not in row or c['target'] == row['target']])
        report = a.evaluate(bundle, self.root)
        self.assertEqual(report['status'], 'ready-for-review')
        self.assertFalse(report['publication_authorized'])
        self.assertEqual(report['acceptance'], 'human-review-required')
        bundle['records'][0]['status'] = 'deferred'
        self.assertEqual(a.evaluate(bundle, self.root)['status'], 'blocked')

    def test_cli_blocked_exit_and_no_overwrite(self):
        output = self.root / 'report.json'
        command = [sys.executable, n.ROOT / 'scripts/rust-release-acceptance.py', 'check', '--output', output]
        result = subprocess.run(command, capture_output=True)
        self.assertEqual(result.returncode, 2, result.stderr)
        before = output.read_bytes()
        self.assertEqual(subprocess.run(command, capture_output=True).returncode, 1)
        self.assertEqual(output.read_bytes(), before)

    def test_ci_identity_does_not_record_secrets(self):
        with patch.dict(os.environ, {'GITHUB_ACTIONS': 'true', 'APPLE_APP_SPECIFIC_PASSWORD': 'secret'}, clear=True):
            self.assertNotIn('secret', json.dumps(n.ci_identity()))

    def test_notarization_requires_request_id_and_preserves_public_receipt(self):
        with patch.dict(os.environ, {'ANYNOTE_NOTARY_PROFILE': 'test'}), patch.object(n, 'credentials'), patch.object(n, 'run') as run:
            run.return_value = subprocess.CompletedProcess([], 0, '{"status":"Accepted"}')
            with self.assertRaises(ValueError):
                n.notarize(self.root)
            run.return_value.stdout = '{"status":"Accepted","id":"request-id","secret":"not recorded"}'
            self.assertEqual(n.notarize(self.root), {'status': 'Accepted', 'id': 'request-id'})


if __name__ == '__main__':
    unittest.main()
