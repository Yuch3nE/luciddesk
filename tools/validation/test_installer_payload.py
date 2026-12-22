"""Guard the EXE installer's minimal payload without installing on the CI host."""
from pathlib import Path
import re
import runpy
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
# Runtime, Agent support, license and build provenance only.
PAYLOAD = {
    "luciddesk.exe", "luciddesk_explorer.dll", "luciddesk-cli.exe", "updater.exe",
    "skills/luciddesk-control/SKILL.md", "cli.md", "protocol.schema.json",
    "LICENSE", "build.json", "installed",
}
PAYLOAD.update(path.relative_to(ROOT).as_posix()
               for path in (ROOT / 'skills/luciddesk-control').rglob('*') if path.is_file())


def validate(script):
    sections = re.findall(r"(?ms)^\[Files\]\s*\n(.*?)(?=^\[|\Z)", script)
    if len(sections) != 1:
        raise ValueError("Expected exactly one [Files] section")
    plugin_line = 'Source: "{#SourcePath}\\plugins\\*.dll"; DestDir: "{app}\\plugins"; Flags: ignoreversion skipifsourcedoesntexist'
    if sections[0].splitlines().count(plugin_line) != 1:
        raise ValueError("Expected one optional plugin DLL directive")
    installed = set()
    for line in sections[0].splitlines():
        line = line.strip()
        if not line or line.startswith(";") or line == plugin_line:
            continue
        match = re.fullmatch(r'Source: "([^"]+)"; DestDir: "([^"]+)"; Flags: ignoreversion', line)
        if not match:
            raise ValueError(f"Unexpected payload directive: {line}")
        source, destination = (part.replace('\\', '/') for part in match.groups())
        name = source.removeprefix('{#SourcePath}/')
        if name not in PAYLOAD or name in installed:
            raise ValueError(f"Unapproved or duplicate payload: {source}")
        expected_source = 'installed' if name == 'installed' else '{#SourcePath}/' + name
        parent = name.rpartition('/')[0]
        expected_destination = '{app}' + ('/' + parent if parent else '')
        if source != expected_source or destination != expected_destination:
            raise ValueError(f"Unexpected source or destination: {line}")
        installed.add(name)
    if installed != PAYLOAD:
        raise ValueError(f"Missing payload: {sorted(PAYLOAD - installed)}")


class InstallerPayloadTests(unittest.TestCase):
    def test_generated_skill_inventory_is_current(self):
        subprocess.run([sys.executable, str(ROOT / 'tools/packaging/skill-manifest.py')], check=True)

    def test_skill_rejects_broken_anchors_and_unreachable_guides(self):
        check_links = runpy.run_path(str(ROOT / 'tools/packaging/skill-manifest.py'))['check_links']
        docs = {'SKILL.md': '[Search](references/workflows.md#search-and-page)',
                'references/workflows.md': '## Search and page'}
        check_links(docs)
        with self.assertRaisesRegex(SystemExit, 'Broken reference'):
            check_links({**docs, 'references/workflows.md': '## Renamed'})
        with self.assertRaisesRegex(SystemExit, 'Missing entrypoint links'):
            check_links({**docs, 'references/orphan.md': '## Unlinked'})

    def setUp(self):
        self.script = (ROOT / 'installer/LucidDesk.iss').read_text(encoding='utf-8-sig')

    def test_production_payload(self):
        validate(self.script)
        self.assertTrue((ROOT / 'installer/installed').is_file())

    def test_probe_uses_updater_for_both_install_and_uninstall(self):
        probe = self.script.split("function CheckHookReleased(", 1)[1].split("\nend;", 1)[0]
        self.assertIn("ExtractTemporaryFile('updater.exe')", probe)
        for location in ('{app}', '{tmp}'):
            self.assertIn(f"Guard := ExpandConstant('{location}\\updater.exe')", probe)
        self.assertNotIn("luciddesk.exe", probe.lower())
        self.assertIn("Exec(Guard, '--wait-desktop-component'", probe)
        self.assertIn("ewWaitUntilTerminated, ExitCode", probe)

    def test_desktop_shortcut_is_selected_by_default_and_optional(self):
        tasks = re.findall(r'(?m)^Name: "desktopicon";[^\n]+', self.script)
        self.assertEqual(len(tasks), 1)
        self.assertNotRegex(tasks[0], r'\bunchecked\b')
        self.assertRegex(self.script, r'(?m)^Name: "\{autodesktop\}\\[^"\n]+";[^\n]+; Tasks: desktopicon$')

    def test_rejects_broad_copy_and_extra_documentation(self):
        for source in ['*', 'CHANGELOG.md', 'Refresh-App-Icon.ps1']:
            extra = f'Source: "{{#SourcePath}}\\{source}"; DestDir: "{{app}}"; Flags: ignoreversion\n'
            with self.subTest(source=source), self.assertRaises(ValueError):
                validate(self.script.replace('[Files]\n', '[Files]\n' + extra))

    def test_rejects_missing_cli_or_wrong_skill_destination(self):
        with self.assertRaises(ValueError):
            validate('\n'.join(line for line in self.script.splitlines()
                               if not line.startswith('Source: "{#SourcePath}\\luciddesk-cli.exe"')))
        with self.assertRaises(ValueError):
            validate(self.script.replace('DestDir: "{app}\\skills\\luciddesk-control"', 'DestDir: "{app}"'))

    def test_plugins_only_copy_optional_dlls_into_the_plugin_directory(self):
        for script in [
            self.script.replace('plugins\\*.dll', 'plugins\\*'),
            self.script.replace('DestDir: "{app}\\plugins"', 'DestDir: "{app}"'),
            self.script.replace('ignoreversion skipifsourcedoesntexist', 'ignoreversion'),
        ]:
            with self.subTest(script=script), self.assertRaises(ValueError):
                validate(script)

    def test_rejects_each_missing_skill_reference(self):
        for path in sorted(PAYLOAD):
            if '/references/' not in path:
                continue
            with self.subTest(path=path), self.assertRaises(ValueError):
                validate('\n'.join(line for line in self.script.splitlines()
                                   if path.replace('/', '\\') not in line))


if __name__ == '__main__':
    unittest.main()
