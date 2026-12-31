"""Regression checks for version-specific bilingual Release notes."""
from datetime import date
import importlib.util
import json
from pathlib import Path
import re
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("release_notes", ROOT / "tools/release/release-notes.py")
notes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notes)


def changelog_structure(text, headings, baseline):
    """Check the working tree here, before website deployment mixes in older tagged history."""
    releases = {}
    sections = None
    for number, line in enumerate(text.splitlines(), 1):
        if line.startswith("## "):
            if line in ("## 未发布", "## Unreleased") and not releases:
                continue
            match = re.fullmatch(r"## (\d+\.\d+\.\d+) · (.+)", line)
            if not match:
                raise ValueError(f"Invalid version heading on line {number}: {line}")
            version, stamp = match.groups()
            if version in releases:
                raise ValueError(f"Duplicate version {version}")
            if version == "0.2.0" and stamp == baseline:
                stamp = None
            elif date.fromisoformat(stamp).isoformat() != stamp:
                raise ValueError(f"Invalid date for {version}")
            sections = {}
            releases[version] = (stamp, sections)
        elif sections is None or not line.strip() or re.fullmatch(r"<!--.*-->", line.strip()):
            continue
        elif line.lstrip().startswith("#"):
            title = line.removeprefix("### ")
            if not line.startswith("### ") or title not in headings:
                raise ValueError(f"{version} line {number}: unexpected heading {line}")
            index = headings.index(title)
            if sections and index <= max(sections):
                raise ValueError(f"{version} line {number}: repeated or out-of-order {title}")
            sections[index] = 0
        elif line.startswith("- ") and line[2:].strip():
            if not sections:
                raise ValueError(f"{version} line {number}: item before heading")
            sections[index] += 1
        elif sections or re.match(r"\s*[-*+]\s", line):
            raise ValueError(f"{version} line {number}: expected a top-level bullet")
    for version, (_, sections) in releases.items():
        if not sections or not all(sections.values()):
            raise ValueError(f"{version}: empty release or section")
    return releases


class ReleaseNotesTests(unittest.TestCase):
    def test_release_range_uses_previous_stable_release_and_current_tag_links(self):
        text = "\n\n".join(f"## {v}\n\n- {v} [Guide](docs/usage.md)" for v in
                             ["1.11.0", "1.10.0", "1.9.1", "1.9.0", "1.8.0"])
        releases = [{"tag_name": tag, "draft": draft, "prerelease": pre, "published_at": "date"}
                    for tag, draft, pre in [("v1.8.0", False, False), ("1.9.0", False, False),
                                           ("v1.9.1", False, True), ("v1.10.0", False, False),
                                           ("v1.11.0", False, False), ("v1.9.2", True, False)]]
        result = notes.release_range(text, text, "v1.10.0", "owner/repo", releases)
        for suffix in ("setup.exe", "standard.zip", "portable.zip"):
            self.assertEqual(result.count(f"LucidDesk-1.10.0-windows-x64-{suffix}"), 1)
        self.assertNotIn("LucidDesk-1.9.1-", result)
        for label in ("*.sha256", "version.json", "Source code"):
            self.assertIn(label, result)
        self.assertIn("1.9.0 → v1.10.0", result)
        self.assertIn("compare/1.9.0...v1.10.0", result)
        self.assertEqual(re.findall(r"^## (.+)$", result, re.M), ["1.10.0", "1.9.1"])
        self.assertIn("blob/v1.10.0/docs/usage.md", result)
        self.assertNotIn("blob/1.9.1/", result)
        for invalid in [text.replace("## 1.9.1", "## 1.9.2"), text.replace("## 1.10.0", "## 2.0.0")]:
            with self.assertRaises(ValueError):
                notes.release_range(text, invalid, "v1.10.0", "owner/repo", releases)
        with self.assertRaises(ValueError):
            notes.release_range(text.replace("## 1.9.0", "## Missing"), text,
                                "v1.10.0", "owner/repo", releases)
        first = notes.release_range(text, text, "v1.10.0", "owner/repo", [])
        self.assertEqual(re.findall(r"^## (.+)$", first, re.M), ["1.10.0", "1.9.1", "1.9.0", "1.8.0"])

    def test_both_languages_and_tagged_links(self):
        zh = "## 1.2.3 · 2026-09-30\n\n### feat · 新增功能\n\n- 中文 [指南](docs/usage.md)\n\n### fix · 问题修复\n\n- 中文修复\n\n## 1.2.2\n\nOLD"
        en = "## 1.2.3 · 2026-09-30\n\n### feat · Features\n\n- English [Guide](docs/usage.md) [Web](https://example.com)\n\n### fix · Fixes\n\n- English fix\n"
        result = notes.bilingual(zh, en, "v1.2.3", "owner/repo")
        self.assertLess(result.index("- 中文"), result.index("- English"))
        self.assertEqual(result.count("## 1.2.3 · 2026-09-30"), 1)
        self.assertNotIn("## 简体中文", result)
        self.assertNotIn("## English", result)
        for category in ["### feat · 新增功能", "### fix · 问题修复", "### feat · Features", "### fix · Fixes"]:
            self.assertIn(category, result)
        self.assertEqual(result.count("https://github.com/owner/repo/blob/v1.2.3/docs/usage.md"), 2)
        self.assertIn("https://example.com", result)
        self.assertNotIn("OLD", result)

    def test_either_language_must_have_one_nonempty_section(self):
        valid = "## 1.2.3\n\n- Change\n"
        for invalid in ["## 1.2.2\n\n- Older", "## 1.2.3\n", valid + valid]:
            for zh, en in [(valid, invalid), (invalid, valid)]:
                with self.subTest(zh=zh, en=en), self.assertRaises(ValueError):
                    notes.bilingual(zh, en, "v1.2.3", "owner/repo")

    def test_unprefixed_tag_uses_version_section_and_original_tag_in_links(self):
        zh = "## 1.2.3 · 2026-09-30\n\n- 中文 [指南](docs/usage.md)\n\n## 1.2.2\n\nOLD"
        en = "## 1.2.3 · 2026-09-30\n\n- English [Guide](docs/usage.md)\n"
        result = notes.bilingual(zh, en, "1.2.3", "owner/repo")
        self.assertEqual(result.count("## 1.2.3 · 2026-09-30"), 1)
        self.assertEqual(result.count("https://github.com/owner/repo/blob/1.2.3/docs/usage.md"), 2)
        self.assertNotIn("blob/v1.2.3/", result)
        self.assertNotIn("OLD", result)

    def test_invalid_tag(self):
        with self.assertRaises(ValueError):
            notes.extract("## 1.2.3\n\n- Change", "main", "owner/repo")

    def test_repository_versions_and_history_match(self):
        zh = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8-sig")
        en = (ROOT / "CHANGELOG.en.md").read_text(encoding="utf-8-sig")
        versions = lambda text: re.findall(r"^## (\d+\.\d+\.\d+)\b", text, re.M)
        self.assertEqual(versions(zh), versions(en))
        version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
        self.assertEqual(versions(zh)[0], version)
        manifest = json.loads((ROOT / "version.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest["version"], version, "version.json must match the Cargo.toml workspace version")
        lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
        self.assertEqual(next(p["version"] for p in lock["package"] if p["name"] == "luciddesk"), version)
        self.assertEqual(next(p["version"] for p in lock["package"] if p["name"] == "luciddesk-cli"), version)
        for name in ["README.md", "README.en.md"]:
            badges = re.findall(r"badge/(?i:version)-([0-9]+\.[0-9]+\.[0-9]+)-", (ROOT / name).read_text(encoding="utf-8"))
            self.assertEqual(badges, [version])
        self.assertIn(f"**{version}**", zh.split("\n## ")[0])
        self.assertIn(f"**{version}**", en.split("\n## ")[0])

        for ver in versions(zh):
            for tag in (ver, "v" + ver):
                notes.bilingual(zh, en, tag, "Yuch3nE/luciddesk")

    def test_bilingual_section_order_and_counts(self):
        zh = changelog_structure((ROOT / "CHANGELOG.md").read_text(encoding="utf-8-sig"),
                                 ("升级提示", "新功能", "改进", "性能", "修复"), "功能基线，未单独发布")
        en = changelog_structure((ROOT / "CHANGELOG.en.md").read_text(encoding="utf-8-sig"),
                                 ("Upgrading", "New features", "Improvements", "Performance", "Fixes"),
                                 "Feature baseline, not released separately")
        self.assertEqual(list(zh), list(en))
        for version in zh:
            with self.subTest(version=version):
                self.assertEqual(zh[version], en[version], "Mismatched release dates or section counts")

    def test_invalid_changelog_sections(self):
        heading = "## 1.2.3 · 2026-12-31\n"
        for body in ["### Fixes\n", "### Other\n- x", "- x", "### Fixes\n  - x",
                     "### Fixes\n- x\n### Fixes\n- y", "### Fixes\n- x\n### Performance\n- y"]:
            with self.subTest(body=body), self.assertRaises(ValueError):
                changelog_structure(heading + body, ("Performance", "Fixes"), "")

    def test_website_document_versions_match_release(self):
        version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
        documents = {
            "manual-version": ["docs/usage.md", "docs/usage.en.md"],
            "release-doc-version": ["PRIVACY.md", "PRIVACY.en.md", "docs/cli.md",
                                    "docs/installer.md", "docs/portable.md", "docs/package.md"],
        }
        for marker, paths in documents.items():
            for path in paths:
                with self.subTest(path=path):
                    text = (ROOT / path).read_text(encoding="utf-8-sig")
                    self.assertEqual(re.findall(rf"^<!-- {marker}: (.*?) -->$", text, re.M), [version])
                    self.assertRegex(text, r"(?m)^# .+")
                    self.assertRegex(text, r"(?m)^## .+")

    def test_workspace_packages_inherit_version_and_plugins_remain_independent(self):
        workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]
        version = workspace["package"]["version"]
        self.assertRegex(version, r"^\d+\.\d+\.\d+$")
        lock = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]
        for member in workspace["members"]:
            package = tomllib.loads((ROOT / member / "Cargo.toml").read_text())["package"]
            with self.subTest(member=member):
                if member.startswith("plugins/"):
                    self.assertIsInstance(package["version"], str)
                    expected = package["version"]
                else:
                    self.assertEqual(package["version"], {"workspace": True})
                    expected = version
                entries = [p for p in lock if p["name"] == package["name"] and "source" not in p]
                self.assertEqual(len(entries), 1)
                self.assertEqual(entries[0]["version"], expected)


if __name__ == "__main__":
    unittest.main()
