"""Check accepted release assets without calling GitHub."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

spec = importlib.util.spec_from_file_location('refresh_release', Path(__file__).resolve().parents[1] / 'release/refresh-release.py')
refresh = importlib.util.module_from_spec(spec)
spec.loader.exec_module(refresh)


class ReleaseAssetsTests(unittest.TestCase):
    def fixture(self, root, msi, legacy=False):
        sha = 'a' * 40
        for portable in [False, True]:
            edition = 'portable' if portable else 'standard'
            name = f'LucidDesk-0.20.0-windows-x64-{edition}.zip'
            if legacy and not portable:
                name = f'LucidDesk-0.20.0-{sha[:7]}-windows-x64-20261004-120000.zip'
            with zipfile.ZipFile(root / name, 'w') as archive:
                archive.writestr('app/build.json', json.dumps(dict(version='0.20.0', revision=sha[:7],
                    uncommittedChanges=False, portable=portable, files=[])))
        (root / 'LucidDesk-0.20.0-windows-x64-setup.exe').write_bytes(b'exe fixture')
        if msi:
            (root / 'LucidDesk-0.20.0-windows-x64.msi').write_bytes(b'msi fixture')
        for file in list(root.iterdir()):
            file.with_name(file.name + '.sha256').write_text(hashlib.sha256(file.read_bytes()).hexdigest() + '  ' + file.name)
        return sha

    def test_only_legacy_manifests_can_omit_files(self):
        for complete in (False, True):
            with self.subTest(complete=complete), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                sha = self.fixture(root, False)
                path = next(root.glob('*-portable.zip'))
                with zipfile.ZipFile(path) as z:
                    build = json.loads(z.read('app/build.json'))
                build['completeFileList'] = complete
                build['files'] = [dict(file='luciddesk.exe', sha256=hashlib.sha256(b'app').hexdigest())]
                with zipfile.ZipFile(path, 'w') as z:
                    z.writestr('app/build.json', json.dumps(build))
                    z.writestr('app/luciddesk.exe', b'app')
                refresh.verify_zip(path, '0.20.0', sha)
                with zipfile.ZipFile(path, 'a') as z:
                    z.writestr('app/README.md', b'guide')
                if complete:
                    with self.assertRaisesRegex(ValueError, 'ZIP contents'):
                        refresh.verify_zip(path, '0.20.0', sha)
                else:
                    refresh.verify_zip(path, '0.20.0', sha)

    def test_manifest_entries_must_be_present_unique_and_match(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            sha = self.fixture(root, False)
            path = next(root.glob('*-portable.zip'))
            with zipfile.ZipFile(path) as z:
                build = json.loads(z.read('app/build.json'))
            entry = dict(file='luciddesk.exe', sha256=hashlib.sha256(b'app').hexdigest())
            for error, entries, data in [
                ('missing ZIP entry', [entry], None),
                ('duplicate manifest entry', [entry, entry], b'app'),
                ('hash mismatch', [entry], b'changed'),
            ]:
                with self.subTest(error=error):
                    with zipfile.ZipFile(path, 'w') as z:
                        z.writestr('app/build.json', json.dumps(dict(build, files=entries)))
                        if data is not None:
                            z.writestr('app/luciddesk.exe', data)
                    with self.assertRaisesRegex(ValueError, error):
                        refresh.verify_zip(path, '0.20.0', sha)

    def test_failed_build_stops_before_upload(self):
        env = dict(RELEASE_TAG='v0.20.0', SOURCE_RUN_ID='1', SOURCE_SHA='a' * 40)
        with patch.dict(refresh.os.environ, env), patch.object(refresh, 'gh') as gh:
            gh.return_value = json.dumps(dict(status='completed', conclusion='failure'))
            with self.assertRaisesRegex(ValueError, 'Build did not succeed'):
                refresh.main()
            gh.assert_called_once_with('api', 'repos/{owner}/{repo}/actions/runs/1')

    def test_old_and_new_builds_and_corrupt_msi(self):
        for msi, legacy in [(False, False), (False, True), (True, False)]:
            with self.subTest(msi=msi, legacy=legacy), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                sha = self.fixture(root, msi, legacy)
                self.assertEqual(len(refresh.verify_packages(root, 'v0.20.0', sha)), 8 if msi else 6)
                if msi:
                    (root / 'LucidDesk-0.20.0-windows-x64.msi').write_bytes(b'corrupted')
                    with self.assertRaisesRegex(ValueError, 'checksum mismatch'):
                        refresh.verify_packages(root, 'v0.20.0', sha)


if __name__ == '__main__':
    unittest.main()
