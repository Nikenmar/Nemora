"""Static font instances for the native window (docs/gpui/02-renderer.md, R5).

GPUI loads fonts through DirectWrite and sets no variation axes, so every weight the view uses
is cut from the same variable fonts the web build ships:

- Geologica: the six unicode-range subsets of `apps/desktop/src/renderer/src/assets/fonts` are
  instanced per weight and merged back into one file per weight, family "Geologica";
- Material Symbols Rounded (`apps/desktop/node_modules/material-symbols`): the two instances
  `styles.css` asks for, FILL 0 wght 300 opsz 24 ("Material Symbols Rounded Outline") and
  FILL 1 wght 400 opsz 24 ("Material Symbols Rounded Filled").

    python apps/desktop-native/fonts/make_fonts.py

Writes `apps/desktop-native/assets/fonts/*.ttf` (not committed: rebuilt from the sources).
Needs fontTools with brotli (`pip install fonttools brotli`).
"""

from pathlib import Path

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


def symbols() -> None:
    for fill, weight, family in ((0, 300, "Material Symbols Rounded Outline"), (1, 400, "Material Symbols Rounded Filled")):
        font = TTFont(SYMBOLS)
        static = instantiateVariableFont(font, {"FILL": fill, "wght": weight, "opsz": 24, "GRAD": 0}, updateFontNames=False)
        static.flavor = None
        rename(static, family, "Regular", 400)
        static.save(OUT / f"{family.replace(' ', '')}.ttf")
        print(family)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    geologica()
    symbols()
