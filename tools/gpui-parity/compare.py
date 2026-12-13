"""The pixel axis of the GPUI parity check (docs/gpui/03-parity.md, section 5).

    python tools/gpui-parity/compare.py <reference.png> <candidate.png> [--layout <reference.json>]
        [--diff <out.png>] [--json]

Counts the share of pixels whose largest channel difference is within 8. With --layout (the
reference's layout dump, tools/gpui-parity/dump-layout.js), pixels inside a text line's box are
held to 64 instead: Chromium and GPUI anti-alias glyphs differently, and text geometry is checked
on its own axis. The surface passes the pixel axis at 99.0%.

--diff writes the candidate dimmed with the failing pixels in red, text boxes outlined in blue.
"""

import argparse
import json
import sys

import numpy as np
from PIL import Image, ImageDraw

THRESHOLD = 8
TEXT_THRESHOLD = 64
PASS = 99.0


def text_mask(layout_path, shape):
    mask = np.zeros(shape, dtype=bool)
    boxes = []
    with open(layout_path, encoding="utf-8") as f:
        layout = json.load(f)
    for text in layout.get("texts", []):
        for x, y, w, h in text.get("lines", []):
            x0, y0 = max(0, int(np.floor(x))), max(0, int(np.floor(y)))
            x1, y1 = min(shape[1], int(np.ceil(x + w))), min(shape[0], int(np.ceil(y + h)))
            if x1 > x0 and y1 > y0:
                mask[y0:y1, x0:x1] = True
                boxes.append((x0, y0, x1, y1))
    return mask, boxes


def compare(reference, candidate, layout=None, diff=None):
    a = np.asarray(Image.open(reference).convert("RGB"), dtype=np.int16)
    b = np.asarray(Image.open(candidate).convert("RGB"), dtype=np.int16)
    if a.shape != b.shape:
        return {"error": f"size {a.shape[1]}x{a.shape[0]} vs {b.shape[1]}x{b.shape[0]}"}
    delta = np.abs(a - b).max(axis=2)
    limit = np.full(delta.shape, THRESHOLD, dtype=np.int16)
    boxes = []
    if layout:
        mask, boxes = text_mask(layout, delta.shape)
        limit[mask] = TEXT_THRESHOLD
    failing = delta > limit
    share = 100.0 * (1.0 - failing.mean())
    result = {
        "within": round(share, 3),
        "within_plain_8": round(100.0 * (1.0 - (delta > THRESHOLD).mean()), 3),
        "failing_pixels": int(failing.sum()),
        "largest": int(delta.max()),
        "pass": bool(share >= PASS),
    }
    if diff:
        dim = (b // 3).astype(np.uint8)
        dim[failing] = (255, 0, 0)
        image = Image.fromarray(dim)
        draw = ImageDraw.Draw(image)
        for x0, y0, x1, y1 in boxes:
            draw.rectangle((x0, y0, x1 - 1, y1 - 1), outline=(40, 90, 200))
        image.save(diff)
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("reference")
    parser.add_argument("candidate")
    parser.add_argument("--layout")
    parser.add_argument("--diff")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    result = compare(args.reference, args.candidate, args.layout, args.diff)
    if args.json:
        print(json.dumps(result))
    elif "error" in result:
        print(result["error"])
    else:
        print(
            f"{result['within']:.3f}% within (8, 64 in text lines), {result['within_plain_8']:.3f}% within 8, "
            f"{result['failing_pixels']} failing, largest {result['largest']}: {'PASS' if result['pass'] else 'FAIL'}"
        )
    sys.exit(0 if result.get("pass") else 1)


if __name__ == "__main__":
    main()
