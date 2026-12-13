"""Where each text line of a candidate sits against the reference: the geometry of text, read from
pixels while the native build has no layout dump of its own (docs/gpui/03-parity.md, sections 3-5).

    python tools/gpui-parity/text_shift.py <reference.png> <candidate.png> <reference-layout.json>
        [--range 4] [--all]

For every text line box of the reference dump, finds the shift (dx, dy) of the candidate within
±range pixels that matches the reference best, and prints the lines whose best shift is not
(0, 0), grouped by shift. The geometry axis allows 1 px on a baseline.
"""

import argparse
import collections
import json

import numpy as np
from PIL import Image


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("reference")
    parser.add_argument("candidate")
    parser.add_argument("layout")
    parser.add_argument("--range", type=int, default=4)
    parser.add_argument("--all", action="store_true")
    args = parser.parse_args()
    a = np.asarray(Image.open(args.reference).convert("L"), dtype=np.float32)
    b = np.asarray(Image.open(args.candidate).convert("L"), dtype=np.float32)
    layout = json.load(open(args.layout, encoding="utf-8"))
    r = args.range
    groups = collections.defaultdict(list)
    for text in layout["texts"]:
        for x, y, w, h in text["lines"][:1]:
            x0, y0, x1, y1 = int(x), int(y), int(np.ceil(x + w)), int(np.ceil(y + h))
            if x0 - r < 0 or y0 - r < 0 or x1 + r > a.shape[1] or y1 + r > a.shape[0] or w < 3:
                continue
            ref = a[y0:y1, x0:x1]
            if ref.std() < 8:
                continue  # an empty or hidden line
            best = None
            for dy in range(-r, r + 1):
                for dx in range(-r, r + 1):
                    cand = b[y0 + dy : y1 + dy, x0 + dx : x1 + dx]
                    err = float(np.abs(cand - ref).mean())
                    if best is None or err < best[0]:
                        best = (err, dx, dy)
            err, dx, dy = best
            if args.all or (dx, dy) != (0, 0):
                groups[(dx, dy)].append(f"{text['text'][:28]!r}@{round(x)},{round(y)} err {err:.1f}")
    for (dx, dy), items in sorted(groups.items(), key=lambda kv: -len(kv[1])):
        print(f"shift dx={dx:+d} dy={dy:+d}: {len(items)} line(s)")
        for item in items[:12]:
            print("   ", item)


if __name__ == "__main__":
    main()
