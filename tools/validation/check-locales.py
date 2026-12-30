"""Check embedded Fluent catalogs and UI resource references without third-party packages."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]
LANGUAGES = ("zh-CN", "zh-TW", "en-US", "ja-JP", "ko-KR", "de-DE", "ru-RU")


def catalog(project, language):
    result = {}
    path = ROOT / project / "locales" / f"{language}.ftl"
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        if not line.strip() or line.startswith("#") or line[0].isspace():
            continue
        match = re.fullmatch(r"([a-z][a-z0-9-]*) = (.+)", line)
        if not match:
            raise ValueError(f"{path}: invalid message: {line}")
        key, value = match.groups()
        if key in result:
            raise ValueError(f"{path}: duplicate message {key}")
        result[key] = set(re.findall(r"\$([a-zA-Z][a-zA-Z0-9_-]*)", value))
    return result


def check(project):
    baseline = catalog(project, "en-US")
    for language in LANGUAGES:
        other = catalog(project, language)
        if other != baseline:
            raise ValueError(f"{project}/{language}: message IDs or variables differ from en-US")
    # Keys also appear in lookup tables and match arms, outside direct i18n calls.
    unreferenced = set(baseline)
    for path in (ROOT / project / "src").rglob("*.rs"):
        source = path.read_text(encoding="utf-8-sig")
        unreferenced.difference_update(re.findall(r'"([a-z][a-z0-9-]*)"', source))
        for key in re.findall(r'i18n::(?:text|format|wide)\("([^"]+)"', source):
            if key not in baseline:
                raise ValueError(f"{path}: missing message {key}")
        for call in re.finditer(r'i18n::format\("([^"]+)", &\[(.*?)\]\)', source, re.DOTALL):
            key, arguments = call.groups()
            names = set(re.findall(r'\("([a-zA-Z][a-zA-Z0-9_-]*)",', arguments))
            if names != baseline[key]:
                raise ValueError(f"{path}: incorrect arguments for {key}: {names}")
    if unreferenced:
        print(f"{project}: no literal reference found for {', '.join(sorted(unreferenced))}")
    print(f"{project}: validated {len(baseline)} messages in {len(LANGUAGES)} languages.")


if __name__ == "__main__":
    check("app")
    check("plugins/system-monitor")
