"""The pixel axis of the GPUI parity check (docs/gpui/03-parity.md, section 5).

    python tools/gpui-parity/compare.py <reference.png> <candidate.png> [--layout <reference.json>]
        [--box x,y,w,h | --element <dump path>] [--exclude x,y,w,h | --exclude <dump path>]...
        [--diff <out.png>] [--json]

Counts the share of pixels whose largest channel difference is within 8. With --layout (the
reference's layout dump, tools/gpui-parity/dump-layout.js), pixels inside a text line's box are
held to 64 instead: Chromium and GPUI anti-alias glyphs differently, and text geometry is checked
on its own axis. A text field counts as one text line, a line-height tall and centred: the dump
cannot see its placeholder, which Chromium draws in the field's shadow tree. The surface passes the
pixel axis at 99.0%.

--box counts only the pixels of that rectangle (device pixels). --element counts only the pixels
that lie wholly inside an element of the layout dump, given by its path, with its rounded corners:
a pixel the element covers only in part shows what is behind it. For a surface whose page behind
is not ported yet, such as a dialog over Home.

--exclude leaves a rectangle out of the count, or the whole box of an element of the layout dump:
a part of the surface that was changed on purpose. An element follows the reference's layout at
every window size, where a rectangle holds for one.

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


def field_line(element, scale):
    """The line a text field's value or placeholder occupies. Boxes are in device pixels, computed
    styles in CSS pixels: `scale` is the dump's device pixel ratio."""
    x, y, w, h = element["box"]
    line = element.get("style", {}).get("lineHeight", "")
    if not line.endswith("px") or not element.get("style", {}).get("fontSize", "").endswith("px"):
        return None
    height = min(h, float(line[:-2]) * scale)
    return (x, y + (h - height) / 2, w, height)


def text_mask(layout_path, shape):
    mask = np.zeros(shape, dtype=bool)
    boxes = []
    with open(layout_path, encoding="utf-8") as f:
        layout = json.load(f)
    lines = [line for text in layout.get("texts", []) for line in text.get("lines", [])]
    fields = [e for e in layout.get("elements", []) if e.get("tag") in ("input", "textarea")]
    lines += [field_line(field, layout["devicePixelRatio"]) for field in fields]
    for x, y, w, h in filter(None, lines):
        x0, y0 = max(0, int(np.floor(x))), max(0, int(np.floor(y)))
        x1, y1 = min(shape[1], int(np.ceil(x + w))), min(shape[0], int(np.ceil(y + h)))
        if x1 > x0 and y1 > y0:
            mask[y0:y1, x0:x1] = True
            boxes.append((x0, y0, x1, y1))
    return mask, boxes


def find_element(layout_path, path):
    with open(layout_path, encoding="utf-8") as f:
        layout = json.load(f)
    for element in layout.get("elements", []):
        if element.get("path") == path:
            return element, layout["devicePixelRatio"]
    raise SystemExit(f"no element {path} in {layout_path}")


def element_box(layout_path, path):
    return find_element(layout_path, path)[0]["box"]


def element_mask(layout_path, path, shape):
    """The pixels wholly inside the element's border box, rounded corners included. Radii are
    computed styles in CSS pixels; the box is in device pixels."""
    element, scale = find_element(layout_path, path)
    x, y, w, h = element["box"]
    style = element.get("style", {})

    def radius(corner):
        value = style.get(f"border{corner}Radius", "0px")
        return min(float(value[:-2]) * scale, w / 2, h / 2) if value.endswith("px") else 0.0

    ys, xs = np.mgrid[0 : shape[0], 0 : shape[1]]
    mask = (xs >= x) & (xs + 1 <= x + w) & (ys >= y) & (ys + 1 <= y + h)
    for corner, cx, cy, sx, sy in (
        ("TopLeft", x, y, 1, 1),
        ("TopRight", x + w, y, -1, 1),
        ("BottomRight", x + w, y + h, -1, -1),
        ("BottomLeft", x, y + h, 1, -1),
    ):
        r = radius(corner)
        if r <= 0:
            continue
        # The pixel's corner farthest from the arc's centre must lie within the radius.
        centre_x, centre_y = cx + sx * r, cy + sy * r
        far_x = np.where(sx > 0, xs, xs + 1)
        far_y = np.where(sy > 0, ys, ys + 1)
        in_corner = (sx * (centre_x - far_x) > 0) & (sy * (centre_y - far_y) > 0)
        outside = (far_x - centre_x) ** 2 + (far_y - centre_y) ** 2 > r * r
        mask &= ~(in_corner & outside)
    return mask


def region_mask(box, shape):
    x, y, w, h = box
    mask = np.zeros(shape, dtype=bool)
    x0, y0 = max(0, int(np.floor(x))), max(0, int(np.floor(y)))
    x1, y1 = min(shape[1], int(np.ceil(x + w))), min(shape[0], int(np.ceil(y + h)))
    mask[y0:y1, x0:x1] = True
    return mask


def compare(reference, candidate, layout=None, diff=None, box=None, element=None, exclude=()):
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
    if element:
        region = element_mask(layout, element, delta.shape)
    elif box:
        region = region_mask(box, delta.shape)
    else:
        region = np.ones(delta.shape, dtype=bool)
    # Boxes that differ on purpose (a design change made in the native build first) are not counted.
    for left_out in exclude:
        if isinstance(left_out, str):
            left_out = element_box(layout, left_out)
        region &= ~region_mask(left_out, delta.shape)
    failing = (delta > limit) & region
    share = 100.0 * (1.0 - failing.sum() / region.sum())
    result = {
        "within": round(share, 3),
        "within_plain_8": round(100.0 * (1.0 - ((delta > THRESHOLD) & region).sum() / region.sum()), 3),
        "failing_pixels": int(failing.sum()),
        "largest": int(delta[region].max()),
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
    parser.add_argument("--box")
    parser.add_argument("--element")
    parser.add_argument(
        "--exclude", action="append", default=[], help="x,y,w,h or a dump path not counted; repeatable"
    )
    parser.add_argument("--diff")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    box = [float(v) for v in args.box.split(",")] if args.box else None
    if args.element and not args.layout:
        raise SystemExit("--element needs --layout")
    exclude = [left_out if "/" in left_out else [float(v) for v in left_out.split(",")] for left_out in args.exclude]
    result = compare(args.reference, args.candidate, args.layout, args.diff, box, args.element, exclude)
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
