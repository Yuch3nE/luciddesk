"""Check embedded Fluent catalogs and UI resource references without third-party packages."""
from collections import Counter
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]
LANGUAGES = ("zh-CN", "zh-TW", "en-US", "ja-JP", "ko-KR", "de-DE", "ru-RU")


def catalog(project, language, lines):
    result = {}
    path = ROOT / project / "locales" / f"{language}.ftl"
    for line in lines:
        if not line.strip() or line.startswith("#"):
            continue
        match = re.fullmatch(r"([a-z][a-z0-9-]*) = (.+)", line)
        if not match:
            raise ValueError(f"{path}: invalid message: {line}")
        key, value = match.groups()
        if key in result:
            raise ValueError(f"{path}: duplicate message {key}")
        result[key] = value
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


PLACEABLE = re.compile(r'\{\s*"((?:[^"\\]|\\.)*)"\s*\}|\{\s*\$([A-Za-z_][A-Za-z0-9_-]*)\s*\}')
ERROR_KEY_HINT = re.compile(r"error|fail|invalid|unavailable|not-found|missing|conflict|busy|denied|cannot")


def literal_text(value):
    """Use a placeholder for each variable when inspecting punctuation."""
    parts, pos = [], 0
    for match in PLACEABLE.finditer(value):
        parts.append(value[pos:match.start()])
        if match.group(1) is not None:
            text = match.group(1)
            parts.append(re.sub(r'\\(u000[Aa]|["\\])', lambda m: "\n" if m[1].startswith("u") else m[1], text))
        else:
            parts.append("\uFFFC")
        pos = match.end()
    parts.append(value[pos:])
    return "".join(parts).strip()


def check_style(project, raw, messages):
    zh_lines = raw["zh-CN"]

    def line_kind(line):
        if line.startswith("#"):
            return "C"
        if not line.strip():
            return "B"
        return "K"

    for language in LANGUAGES:
        lines = raw[language]
        if len(lines) != len(zh_lines):
            raise ValueError(f"{project}/{language}: line count differs from zh-CN ({len(lines)} != {len(zh_lines)})")
        for index, (line, zh_line) in enumerate(zip(lines, zh_lines)):
            kind = line_kind(line)
            if kind != line_kind(zh_line):
                raise ValueError(f"{project}/{language}:{index + 1}: comment/blank/key position differs from zh-CN")
            if kind == "K" and line.split(" = ", 1)[0] != zh_line.split(" = ", 1)[0]:
                raise ValueError(f"{project}/{language}:{index + 1}: key position differs from zh-CN")

    # The first line can be a file header. A message comment must lead to a key.
    for index, line in enumerate(zh_lines):
        if not line.startswith("#"):
            continue
        at_end = index + 1 == len(zh_lines)
        if at_end or (index > 0 and not zh_lines[index + 1].strip()):
            raise ValueError(f"{project}/zh-CN:{index + 1}: orphan comment without a message")

    if project != "app":
        return

    zh_values = messages["zh-CN"]
    en_values = messages["en-US"]

    for key, value in zh_values.items():
        text = literal_text(value)
        if "「" in text or "」" in text:
            raise ValueError(f"app/zh-CN/{key}: use curly quotes “…” instead of 「」")
        if "。 " in text:
            raise ValueError(f"app/zh-CN/{key}: remove ASCII space after full-width period")
        if re.search(r"[\u4e00-\u9fff]\(|\)[\u4e00-\u9fff]", text):
            raise ValueError(f"app/zh-CN/{key}: use full-width parentheses next to Chinese text")

    warnings = []
    for key, value in zh_values.items():
        if key.endswith("-description"):
            text = literal_text(value)
            if len(text) >= 10 and " · " not in text and not text.endswith(("。", "？", "…", "：", ":")):
                warnings.append(f"{key} looks like a description sentence without final period")

    duplicates = {}
    for key, value in zh_values.items():
        if "$" not in value and ERROR_KEY_HINT.search(key):
            text = literal_text(value)
            if len(text) >= 4:
                duplicates.setdefault(text, []).append(key)
    for text, keys in sorted(duplicates.items()):
        if len(keys) < 2:
            continue
        en_texts = {literal_text(en_values[k]).strip() for k in keys}
        if len(en_texts) > 1:
            warnings.append(f"error-like keys {', '.join(keys)} share zh-CN text {text!r} but different en-US text")

    for warning in warnings:
        print(f"{project}: warning: {warning}")


def check_catalogs(project, raw):
    messages = {language: catalog(project, language, lines) for language, lines in raw.items()}

    def variables(value):
        return Counter(m[2] for m in PLACEABLE.finditer(value) if m[2])

    baseline = {key: variables(value) for key, value in messages["en-US"].items()}
    for language, entries in messages.items():
        if entries.keys() != baseline.keys():
            raise ValueError(f"{project}/{language}: message IDs differ from en-US")
        for key, value in entries.items():
            if variables(value) != baseline[key]:
                raise ValueError(f"{project}/{language}/{key}: variables or occurrence counts differ from en-US")
    check_style(project, raw, messages)
    return baseline


def check(project):
    raw = {
        language: (ROOT / project / "locales" / f"{language}.ftl").read_text(encoding="utf-8-sig").splitlines()
        for language in LANGUAGES
    }
    baseline = check_catalogs(project, raw)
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
            if names != set(baseline[key]):
                raise ValueError(f"{path}: incorrect arguments for {key}: {names}")
    if unreferenced:
        print(f"{project}: no literal reference found for {', '.join(sorted(unreferenced))}")
    print(f"{project}: validated {len(baseline)} messages in {len(LANGUAGES)} languages.")


if __name__ == "__main__":
    check("app")
    check("plugins/system-monitor")
