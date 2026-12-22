"""Verify MSI Skill layout without installing anything on the test host."""
from pathlib import Path
import os
import shutil
import subprocess
import tempfile
import unittest
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]


@unittest.skipUnless(os.name == 'nt', 'MSI generation requires PowerShell 7 on Windows')
class MsiPayloadTests(unittest.TestCase):
    def test_changed_or_unlisted_reference_is_rejected_before_staging(self):
        with tempfile.TemporaryDirectory(prefix='luciddesk-stale-skill-') as temporary:
            root = Path(temporary)
            skill = root / 'skills/luciddesk-control'
            shutil.copytree(ROOT / 'skills/luciddesk-control', skill)
            dest = root / 'staged'
            for name, error in [('installation.md', b'Stale Skill manifest'),
                                ('unlisted.md', b'Skill directory differs')]:
                with self.subTest(name=name):
                    file = skill / 'references' / name
                    file.write_bytes(b'changed')
                    result = subprocess.run(['pwsh', '-NoProfile', '-File', str(ROOT / 'tools/packaging/stage-agent-payload.ps1'),
                                             '-SourceRoot', str(root), '-Destination', str(dest)], capture_output=True)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(error, result.stderr)
                    self.assertFalse(dest.exists())
                    if (original := ROOT / file.relative_to(root)).exists():
                        shutil.copyfile(original, file)

    def test_skill_files_keep_their_directory_and_content(self):
        with tempfile.TemporaryDirectory(prefix='luciddesk-msi-payload-') as temporary:
            root = Path(temporary)
            source = root / 'package with spaces'
            subprocess.run(['pwsh', '-NoProfile', '-File', str(ROOT / 'tools/packaging/stage-agent-payload.ps1'),
                            '-SourceRoot', str(ROOT), '-Destination', str(source)],
                           check=True, capture_output=True)
            output = root / 'payload.wxs'
            plugin = source / 'plugins' / 'example.dll'
            plugin.parent.mkdir()
            plugin.write_bytes(b'plugin-payload-fixture')
            subprocess.run(['pwsh', '-NoProfile', '-File', str(ROOT / 'tools/packaging/msi-payload.ps1'),
                            '-SourcePath', str(source), '-RepoRoot', str(ROOT), '-OutputFile', str(output)],
                           check=True, capture_output=True)
            ns = {'w': 'http://wixtoolset.org/schemas/v4/wxs'}
            tree = ET.parse(output)
            parents = {}
            for ref in tree.findall('.//w:DirectoryRef', ns):
                for directory in ref:
                    parents[directory.attrib['Id']] = (ref.attrib['Id'], directory.attrib['Name'])

            def path_for(directory):
                if directory == 'INSTALLFOLDER':
                    return Path()
                parent, name = parents[directory]
                return path_for(parent) / name

            installed = {}
            for component in tree.findall('.//w:Component', ns):
                for file in component.findall('w:File', ns):
                    origin = Path(file.attrib['Source'])
                    destination = path_for(component.attrib.get('Directory', 'INSTALLFOLDER')) / file.attrib.get('Name', origin.name)
                    self.assertNotIn(destination, installed)
                    installed[destination] = origin
            for file in (ROOT / 'skills/luciddesk-control').rglob('*'):
                if file.is_file():
                    relative = file.relative_to(ROOT)
                    self.assertEqual(installed[relative].read_bytes(), file.read_bytes())
            self.assertEqual(installed[Path('plugins/example.dll')].read_bytes(), plugin.read_bytes())


if __name__ == '__main__':
    unittest.main()
