"""Check accepted release assets without calling GitHub."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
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

    def test_old_and_new_builds_and_corrupt_msi(self):
        for msi, legacy in [(False, False), (False, True), (True, False)]:
            with self.subTest(msi=msi, legacy=legacy), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                sha = self.fixture(root, msi, legacy)
                self.assertEqual(len(refresh.verify_packages(root, 'v0.20.0', sha)), 8 if msi else 6)
                if msi:
                    (root / 'LucidDesk-0.20.0-windows-x64.msi').write_bytes(b'corrupted')
                    with self.assertRaises(AssertionError):
                        refresh.verify_packages(root, 'v0.20.0', sha)


if __name__ == '__main__':
    unittest.main()
