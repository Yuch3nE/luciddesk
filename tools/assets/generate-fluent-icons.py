# /// script
# dependencies = ["fonttools==4.69.1"]
# ///
"""Build LucidDesk's private icon font from Fluent UI System Icons 1.1.347."""
import hashlib
import io
import json
from pathlib import Path
import re
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._c_m_a_p import CmapSubtable

ROOT = Path(__file__).resolve().parents[2] / "crates/luciddesk-window"
SOURCE = ROOT / "src/control_style/icons.rs"
OUTPUT = ROOT / "assets/fluent-icons.ttf"


def read_source(path, digest):
    data = Path(path).read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"Expected the original 1.1.347 asset: {path}")
    return data


def build(ttf, mapping):
    font = TTFont(io.BytesIO(ttf), recalcTimestamp=False)
    original = font.getBestCmap()
    source = SOURCE.read_text(encoding="utf-8")
    family = re.search(r'ICON_FONT_FAMILY: &str = "([^"]+)"', source)[1]
    slots = {}
    for line in source.split("icons! {", 1)[1].splitlines():
        if not line.strip() or line.strip() == "}":
            continue
        match = re.fullmatch(r'\s*\w+ = "\\u\{([a-f0-9]+)\}" => (\w+),', line)
        if not match:
            raise ValueError(f"Invalid icon entry: {line}")
        slot = int(match[1], 16)
        name = original[mapping[f"ic_fluent_{match[2]}_regular"]]
        if slot in slots or not 0xE000 <= slot <= 0xF8FF or not font["glyf"][name].numberOfContours:
            raise ValueError(f"Invalid slot or empty outline: {line}")
        slots[slot] = name

    builder = subset.Subsetter()
    builder.populate(glyphs=slots.values())
    builder.subset(font)
    cmap = CmapSubtable.newSubtable(4)
    cmap.platformID, cmap.platEncID, cmap.language = 3, 1, 0
    cmap.cmap = slots
    font["cmap"].tables = [cmap]
    font["OS/2"].usFirstCharIndex = min(slots)
    font["OS/2"].usLastCharIndex = max(slots)
    font["OS/2"].recalcUnicodeRanges(font)
    names = font["name"]
    for rec in list(names.names):
        if rec.nameID in (1, 3, 4, 6, 16):
            value = family.replace(" ", "") if rec.nameID == 6 else family
            names.setName(value, rec.nameID, rec.platformID, rec.platEncID, rec.langID)
    license_text = OUTPUT.with_suffix(".LICENSE.txt").read_text(encoding="utf-8")
    names.setName(license_text, 13, 3, 1, 0x409)
    result = io.BytesIO()
    font.save(result)
    if TTFont(result).getBestCmap().keys() != slots.keys():
        raise ValueError("Incomplete icon subset")
    OUTPUT.write_bytes(result.getvalue())
    print(f"{len(slots)} slots, {len(set(slots.values()))} glyphs, {len(result.getvalue())} bytes")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Usage: uv run generate-fluent-icons.py <Regular.ttf> <Regular.json>")
    build(
        read_source(sys.argv[1], "dcbc53cef37733e7b872c9909aec4d09dab7583879ccebc6c8574236280f1efb"),
        json.loads(read_source(sys.argv[2], "0b2a831d13a0601e68298ee806971299e18837bb78815170f3464ed476be6ec6")),
    )
