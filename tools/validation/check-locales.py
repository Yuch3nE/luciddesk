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


CHAR_LITERAL = re.compile(r"'(?:\\u\{[0-9a-fA-F_]+\}|\\x[0-9a-fA-F]{2}|\\.|[^\\'\n])'")


def mask_rust(source):
    """Return code without comments and a same-length mask with literals hidden as well."""
    code = list(source)
    out = list(source)
    i, n = 0, len(source)

    def blank(a, b):
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        ch, nxt = source[i], source[i + 1] if i + 1 < n else ""
        if ch == "/" and nxt == "/":
            end = source.find("\n", i + 2)
            end = n if end == -1 else end
            blank(i, end)
            code[i:end] = out[i:end]
            i = end
            continue
        if ch == "/" and nxt == "*":
            depth, j = 1, i + 2
            while j < n and depth:
                if source.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif source.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            blank(i, j)
            code[i:j] = out[i:j]
            i = j
            continue
        if ch == "r" or (ch == "b" and nxt == "r"):
            rpos = i + (1 if ch == "b" else 0)
            j, hashes = rpos + 1, 0
            while j < n and source[j] == "#":
                hashes += 1
                j += 1
            if j < n and source[j] == '"':
                closing = '"' + "#" * hashes
                end = source.find(closing, j + 1)
                end = n if end == -1 else end + len(closing)
                blank(i, end)
                i = end
                continue
        if ch == '"':
            j = i + 1
            while j < n:
                if source[j] == "\\":
                    j += 2
                    continue
                if source[j] == '"':
                    j += 1
                    break
                j += 1
            blank(i, min(j, n))
            i = j
            continue
        if ch == "'" or (ch == "b" and nxt == "'"):
            quote = i + (1 if ch == "b" else 0)
            m = CHAR_LITERAL.match(source, quote)
            if m:
                blank(i, m.end())
                i = m.end()
                continue
        i += 1
    return "".join(code), "".join(out)


TEST_ATTR = re.compile(r"#\s*\[\s*(?:cfg\s*\(\s*test\s*\)|test)\s*\]")


def strip_test_items(source, masked):
    """Skip test declarations, including nested items, attributes and array types."""
    parts, pos = [], 0
    while match := TEST_ATTR.search(masked, pos):
        parts.append(source[pos:match.start()])
        depth = 0
        for i in range(match.end(), len(masked)):
            ch = masked[i]
            if ch in "([{":
                depth += 1
            elif ch in ")]}":
                depth -= 1
            # Only a top-level terminator ends an item. In particular, the
            # semicolon in [T; N] is part of the type, not the declaration.
            if depth == 0 and ch in ";}":
                pos = i + 1
                break
        else:
            raise ValueError("unterminated test item after " + match.group())
    parts.append(source[pos:])
    return "".join(parts)


def check(project):
    baseline = catalog(project, "en-US")
    for language in LANGUAGES:
        other = catalog(project, language)
        if other != baseline:
            raise ValueError(f"{project}/{language}: message IDs or variables differ from en-US")
    # Keys also appear in lookup tables and match arms, outside direct i18n calls.
    # Test modules and test-only files must not keep dead production messages alive.
    unreferenced = set(baseline)
    for path in (ROOT / project / "src").rglob("*.rs"):
        source, masked = mask_rust(path.read_text(encoding="utf-8-sig"))
        name = path.name
        rel_dirs = path.relative_to(ROOT / project / "src").parts[:-1]
        is_test_file = name == "tests.rs" or name.endswith("_tests.rs") or "tests" in rel_dirs
        if not is_test_file:
            production = strip_test_items(source, masked)
            unreferenced.difference_update(re.findall(r'"([a-z][a-z0-9-]*)"', production))
        for key in re.findall(r'i18n::(?:text|format|wide)\(\s*"([^"]+)"', source):
            if key not in baseline:
                raise ValueError(f"{path}: missing message {key}")
        for call in re.finditer(r'i18n::format\(\s*"([^"]+)",\s*&\[(.*?)\]\s*,?\s*\)', source, re.DOTALL):
            key, arguments = call.groups()
            names = set(re.findall(r'\(\s*"([a-zA-Z][a-zA-Z0-9_-]*)"\s*,', arguments))
            if names != baseline[key]:
                raise ValueError(f"{path}: incorrect arguments for {key}: {names}")
    if unreferenced:
        print(f"{project}: no literal reference found for {', '.join(sorted(unreferenced))}")
    print(f"{project}: validated {len(baseline)} messages in {len(LANGUAGES)} languages.")


if __name__ == "__main__":
    check("app")
    check("plugins/system-monitor")
