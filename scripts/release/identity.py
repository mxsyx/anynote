"""Ephemeral CI certificate import. Secrets remain in environment/private temp files."""
import argparse
import base64
import os
from pathlib import Path
import secrets
from native import run


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('command', choices=['prepare', 'cleanup'])
    parser.add_argument('--target', choices=['mac'], required=True)
    args = parser.parse_args()
    directory = Path(os.environ['RUNNER_TEMP']) / 'anynote-signing'
    if args.command == 'cleanup':
        if (directory / 'identity.keychain-db').exists():
            run(['security', 'delete-keychain', directory / 'identity.keychain-db'], capture_output=True)
        import shutil
        shutil.rmtree(directory, ignore_errors=True)
        return
    directory.mkdir(mode=0o700, exist_ok=False)
    encoded = os.environ['ANYNOTE_MAC_CERTIFICATE_B64']
    certificate = directory / 'identity.p12'
    certificate.write_bytes(base64.b64decode(encoded, validate=True))
    certificate.chmod(0o600)
    password = os.environ['ANYNOTE_MAC_CERTIFICATE_PASSWORD']
    keychain = directory / 'identity.keychain-db'
    key_password = secrets.token_urlsafe(32)
    run(['security', 'create-keychain', '-p', key_password, keychain], capture_output=True)
    run(['security', 'set-keychain-settings', '-lut', '21600', keychain], capture_output=True)
    run(['security', 'unlock-keychain', '-p', key_password, keychain], capture_output=True)
    run(['security', 'import', certificate, '-k', keychain, '-P', password, '-T', '/usr/bin/codesign'], capture_output=True)
    run(['security', 'set-key-partition-list', '-S', 'apple-tool:,apple:', '-s', '-k', key_password, keychain], capture_output=True)
    profile = 'anynote.native.release'
    run(['xcrun', 'notarytool', 'store-credentials', profile, '--keychain', keychain,
         '--apple-id', os.environ['APPLE_ID'], '--team-id', os.environ['ANYNOTE_MAC_TEAM_ID'],
         '--password', os.environ['APPLE_APP_SPECIFIC_PASSWORD']], capture_output=True)
    with Path(os.environ['GITHUB_ENV']).open('a') as stream:
        stream.write(f'ANYNOTE_MAC_KEYCHAIN={keychain}\nANYNOTE_NOTARY_PROFILE={profile}\n')
    certificate.unlink()


if __name__ == '__main__':
    try:
        main()
    except Exception:
        # Subprocess repr includes passwords. Never print it or secret values.
        raise SystemExit('Signing identity setup/cleanup failed; verify configured secrets and native identity permissions.') from None
