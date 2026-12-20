"""Static font instances for the native window (docs/gpui/02-renderer.md, R5).

GPUI loads fonts through DirectWrite and sets no variation axes, so every weight the view uses
is cut from the same variable fonts the web build ships:

- Geologica: the six unicode-range subsets of `apps/desktop/src/renderer/src/assets/fonts` are
  instanced per weight and merged back into one file per weight, family "Geologica";
- Material Symbols Rounded (`apps/desktop/node_modules/material-symbols`): the two instances
  `styles.css` asks for, FILL 0 wght 300 opsz 24 ("Material Symbols Rounded Outline") and
  FILL 1 wght 400 opsz 24 ("Material Symbols Rounded Filled"), cut down to the icons the sources
  name. The view writes an icon's name and the font's ligatures turn it into the icon, so the cut
  keeps the ligatures of every name that stands in quotes in the native app's or the crates' Rust
  sources, and drops the others with their glyphs: subsetting by the letters alone would keep every
  icon, as all of them are spelled with the same letters. `icons.txt` beside the fonts lists every
  name of the font, `+` kept and `-` cut; a test of the native app reads it to find an icon named
  since the fonts were made.

    python apps/desktop-native/fonts/make_fonts.py [symbols]

Writes `apps/desktop-native/assets/fonts/*.ttf` (not committed: rebuilt from the sources); with
`symbols`, only the icon fonts.
Needs fontTools with brotli (`pip install fonttools brotli`).
"""

import re
import sys
from pathlib import Path

from fontTools import subset
from fontTools.merge import Merger
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
GEOLOGICA = REPO / "apps/desktop/src/renderer/src/assets/fonts"
SYMBOLS = REPO / "apps/desktop/node_modules/material-symbols/material-symbols-rounded.woff2"
OUT = HERE.parent / "assets/fonts"

# Every weight the web view's CSS uses (docs/gpui/01-inventory.md, section 3).
WEIGHTS = [100, 200, 300, 400, 500, 600, 650, 700, 900]
SUBSETS = ["latin", "latin-ext", "cyrillic", "cyrillic-ext", "greek", "vietnamese"]
WEIGHT_NAMES = {100: "Thin", 200: "ExtraLight", 300: "Light", 400: "Regular", 500: "Medium",
                600: "SemiBold", 650: "SemiBold650", 700: "Bold", 900: "Black"}


def rename(font: TTFont, family: str, style: str, weight: int) -> None:
    """One family, one style per file, the weight DirectWrite matches on."""
    name = font["name"]
    full = f"{family} {style}".strip()
    postscript = f"{family}-{style}".replace(" ", "")
    for record in list(name.names):
        if record.nameID in (16, 17, 21, 22, 25):
            name.removeNames(nameID=record.nameID)
    for name_id, value in ((1, family), (2, "Regular"), (3, postscript), (4, full), (6, postscript)):
        name.setName(value, name_id, 3, 1, 0x409)
        name.setName(value, name_id, 1, 0, 0)
    name.setName(family, 16, 3, 1, 0x409)
    name.setName(style, 17, 3, 1, 0x409)
    font["OS/2"].usWeightClass = weight
    font["OS/2"].fsSelection = (font["OS/2"].fsSelection & ~0b1100001) | 0b1000000  # REGULAR
    font["head"].macStyle = 0


def geologica() -> None:
    for weight in WEIGHTS:
        parts = []
        for subset in SUBSETS:
            font = TTFont(GEOLOGICA / f"Geologica-{subset}.woff2")
            static = instantiateVariableFont(font, {"wght": weight}, updateFontNames=False)
            static.flavor = None
            path = OUT / f".part-{subset}-{weight}.ttf"
            static.save(path)
            parts.append(path)
        merged = Merger().merge([str(p) for p in parts])
        for p in parts:
            p.unlink()
        rename(merged, "Geologica", WEIGHT_NAMES[weight], weight)
        merged.save(OUT / f"Geologica-{weight}.ttf")
        print(f"Geologica {weight}")


def ligatures(font: TTFont):
    """Every ligature subtable of the font, with the letters its glyphs stand for."""
    letter_of = {glyph: chr(code).lower() for code, glyph in font.getBestCmap().items() if code < 0x80}
    subtables = []
    for lookup in font["GSUB"].table.LookupList.Lookup:
        for table in lookup.SubTable:
            table = getattr(table, "ExtSubTable", None) or table
            if getattr(table, "ligatures", None):
                subtables.append(table)
    return subtables, letter_of


def icon_names(font: TTFont) -> dict[str, str]:
    """Icon name -> the glyph its ligature makes."""
    subtables, letter_of = ligatures(font)
    names = {}
    for table in subtables:
        for first, entries in table.ligatures.items():
            for entry in entries:
                parts = [first, *entry.Component]
                if all(part in letter_of for part in parts):
                    names.setdefault("".join(letter_of[part] for part in parts), entry.LigGlyph)
    return names


def named_in_sources() -> set[str]:
    """Every lower-case word that stands in quotes in the Rust sources the native app is built from;
    an icon is always named so, as the view takes icon names as `&'static str`. The same words as the
    native app's test of the fonts finds: overlapping, so `"a" "b"` gives both."""
    words = set()
    roots = [REPO / "apps/desktop-native/src", *(REPO / "crates").glob("*/src")]
    for root in roots:
        for path in root.rglob("*.rs"):
            words |= set(re.findall(r'(?="([a-z0-9_]+)")', path.read_text(encoding="utf-8")))
    return words


def keep_icons(font: TTFont, names: set[str]) -> None:
    """Cuts the font down to the icons `names`, reached by their ligatures as before."""
    subtables, letter_of = ligatures(font)

    def name_of(first: str, entry) -> str:
        return "".join(letter_of.get(part, "?") for part in [first, *entry.Component])

    for table in subtables:
        for first in list(table.ligatures):
            kept = [entry for entry in table.ligatures[first] if name_of(first, entry) in names]
            if kept:
                table.ligatures[first] = kept
            else:
                del table.ligatures[first]
    options = subset.Options()
    options.layout_features = ["*"]
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    subsetter = subset.Subsetter(options)
    # The letters the names are written with; the ligatures that are left bring their icons along.
    subsetter.populate(unicodes=[ord(letter) for letter in set(letter_of.values()) if re.fullmatch(r"[a-z0-9_]", letter)])
    subsetter.subset(font)


def symbols() -> None:
    wanted = named_in_sources()
    for fill, weight, family in ((0, 300, "Material Symbols Rounded Outline"), (1, 400, "Material Symbols Rounded Filled")):
        font = TTFont(SYMBOLS)
        static = instantiateVariableFont(font, {"FILL": fill, "wght": weight, "opsz": 24, "GRAD": 0}, updateFontNames=False)
        static.flavor = None
        every = icon_names(static)
        kept = sorted(name for name in every if name in wanted)
        keep_icons(static, set(kept))
        left = icon_names(static)
        if sorted(left) != kept:
            raise SystemExit(f"{family}: the cut font spells {len(left)} icons, not the {len(kept)} kept")
        rename(static, family, "Regular", 400)
        static.save(OUT / f"{family.replace(' ', '')}.ttf")
        print(f"{family}: {len(kept)} of {len(every)} icons")
    lines = [f"{'+' if name in wanted else '-'}{name}" for name in sorted(every)]
    (OUT / "icons.txt").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    if sys.argv[1:] != ["symbols"]:
        geologica()
    symbols()
