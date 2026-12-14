"""Builds the parity reference from three passes of the web build (docs/gpui/03-parity.md).

    python tools/gpui-parity/make-golden.py <pass1> <pass2> <pass3> <out>

Each pass is a `shots.mjs --label` folder with `png/` and `layout/`. Every shot of the reference is
the per-pixel median of its three passes: where the passes agree it is that shot unchanged, and
where the GPU raster of a canvas or a blurred background varies from run to run, it is the middle
value of each pixel instead of whichever pass happened to be first. Layout dumps are taken from the
first pass; a dump that differs between passes is reported, since layout must repeat exactly.

Prints, per shot that the passes do not agree on, the largest share of pixels any pass has more
than 8 away from the median.
"""

import json
import shutil
import sys
from pathlib import Path

import numpy as np
from PIL import Image


def main():
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    passes = [Path(p) for p in sys.argv[1:4]]
    out = Path(sys.argv[4])
    (out / "png").mkdir(parents=True, exist_ok=True)
    (out / "layout").mkdir(parents=True, exist_ok=True)
    names = sorted(p.name for p in (passes[0] / "png").glob("*.png"))
    missing = [n for n in names for p in passes[1:] if not (p / "png" / n).exists()]
    if missing:
        sys.exit(f"missing in a pass: {missing[:5]}")
    varying = []
    for name in names:
        frames = [np.asarray(Image.open(p / "png" / name).convert("RGB")) for p in passes]
        if all(np.array_equal(frames[0], f) for f in frames[1:]):
            shutil.copyfile(passes[0] / "png" / name, out / "png" / name)
        else:
            median = np.median(np.stack(frames), axis=0).astype(np.uint8)
            Image.fromarray(median).save(out / "png" / name)
            spread = max(
                float((np.abs(f.astype(np.int16) - median).max(axis=2) > 8).mean()) * 100 for f in frames
            )
            varying.append((name, spread))
    layout_differs = []
    for dump in sorted((passes[0] / "layout").glob("*.json")):
        texts = [(p / "layout" / dump.name).read_text(encoding="utf-8") for p in passes]
        if any(json.loads(t) != json.loads(texts[0]) for t in texts[1:]):
            layout_differs.append(dump.name)
        shutil.copyfile(dump, out / "layout" / dump.name)
    print(f"{len(names)} shots, {len(names) - len(varying)} identical in all passes, {len(varying)} taken as the median")
    for name, spread in varying:
        print(f"  median {name}: a pass is {spread:.3f}% over 8 from it")
    print(f"layout dumps differing between passes: {len(layout_differs)} {layout_differs[:10]}")


if __name__ == "__main__":
    main()
