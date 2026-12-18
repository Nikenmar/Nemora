"""Photographs one renderer scene in Edge and in GPUI and compares them (docs/gpui/02-renderer.md,
section 7).

    python tools/gpui-parity/r_scene.py r8

Writes the scene's pictures, the Edge shot (`web.png`), the GPUI shot (`native.png`) and the
difference (`diff.png`) to apps/desktop-native/target/gpui-parity/r/<scene>/. The scene passes when
99% of all pixels are within 8 per channel and, outside its text, 99.9% are within 24: the chapter's
allowance for the edges of roundings and blurs. Text is left out of the second test because Edge
and GPUI anti-alias glyphs differently; a page lists its text boxes in
`<meta name="text-boxes" content="x,y,w,h; ...">`. Without the second test a scene whose feature
is missing altogether can still pass the first: the corners R8 clips are under 1% of the frame.

A scene of text lines (`<meta name="text-lines" content="top,step,count">`, R12) is mostly
anti-aliasing, so it is passed line by line instead of by the 99%: each line's ink starts and ends
within 1 px of Edge's, the native line matches best where it is (no shift within 3 px), and its mean
difference is at most 1.5 of 255. A wrong font or order moves the ink or the best shift.

The native side is built with `cargo build --features parity --example r_scenes` first and runs on
a desktop of its own (`hidden.py`), never over the user's work.
"""

import argparse
import re
import subprocess
import sys
from pathlib import Path

import numpy as np
from hidden import App
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
NATIVE = ROOT / "apps" / "desktop-native"
SCENES = Path(__file__).resolve().parent / "r_scenes"
SIZE = (800, 600)
EDGE = Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
# Scenes that are another scene's page in another language: the page and its <html> tag.
VARIANTS = {"r12-zh": ("r12", '<html lang="zh-CN">')}


def pictures(out):
    """Two pictures with soft gradients and hard edges, so a clip shows on both."""
    y, x = np.mgrid[0:194, 0:314]
    a = np.stack([x * 255 / 313, y * 255 / 193, 255 - x * 200 / 313], axis=-1)
    a[((x // 16 + y // 16) % 2) == 0] *= 0.7
    Image.fromarray(a.astype(np.uint8)).save(out / "a.png")
    y, x = np.mgrid[0:240, 0:320]
    b = np.stack([200 - y * 150 / 239, 80 + x * 120 / 319, 120 + y * 100 / 239], axis=-1)
    b[(x - 160) ** 2 + (y - 120) ** 2 < 70**2] = [250, 240, 220]
    Image.fromarray(b.astype(np.uint8)).save(out / "b.png")


def page_of(scene):
    base, tag = VARIANTS.get(scene, (scene, None))
    page = (SCENES / f"{base}.html").read_text(encoding="utf-8")
    return page.replace("<html>", tag, 1) if tag else page


def web(scene, out):
    page = page_of(scene).replace("{{FONTS}}", (NATIVE / "assets" / "fonts").as_uri())
    (out / f"{scene}.html").write_text(page, encoding="utf-8")
    shot = out / "web.png"
    subprocess.run(
        [str(EDGE), "--headless=new", "--hide-scrollbars", "--force-device-scale-factor=1",
         f"--window-size={SIZE[0]},{SIZE[1]}", f"--screenshot={shot}", (out / f"{scene}.html").as_uri()],
        check=True, capture_output=True, timeout=120,
    )
    return shot


def native(scene, out):
    exe = NATIVE / "target" / "debug" / "examples" / "r_scenes.exe"
    shot = out / "native.png"
    code = App([str(exe), "--scene", scene, "--assets", str(out), "--capture", str(shot)]).wait(120)
    if code != 0:
        sys.exit(f"the native scene exited with {code}")
    return shot


def text_boxes(scene):
    found = re.search(r'<meta name="text-boxes" content="([^"]*)">', page_of(scene))
    if not found:
        return []
    return [tuple(int(v) for v in box.split(",")) for box in found.group(1).split(";") if box.strip()]


def text_lines(scene):
    """The tops of a text scene's lines, or none."""
    found = re.search(r'<meta name="text-lines" content="(\d+),(\d+),(\d+)">', page_of(scene))
    if not found:
        return []
    top, step, count = (int(v) for v in found.groups())
    return [top + step * index for index in range(count)]


def compare_lines(web_shot, native_shot, tops):
    """Per line: where its ink starts and ends in Edge and natively, the shift within 3 px at which
    the two match best, and their mean difference there; and whether the line passes."""
    a = np.asarray(Image.open(web_shot).convert("L"), dtype=np.float32)
    b = np.asarray(Image.open(native_shot).convert("L"), dtype=np.float32)
    background = np.median(a)

    def ink(image, top):
        columns = np.where((image[top - 4 : top + 32, :] > background + 40).any(axis=0))[0]
        return (int(columns[0]), int(columns[-1])) if len(columns) else (-1, -1)

    lines = []
    for top in tops:
        crop = a[top - 4 : top + 32, 10:790]
        best = min(
            (float(np.abs(crop - b[top - 4 + dy : top + 32 + dy, 10 + dx : 790 + dx]).mean()), dx, dy)
            for dy in range(-3, 4)
            for dx in range(-3, 4)
        )
        web_ink, native_ink = ink(a, top), ink(b, top)
        passes = (
            all(abs(w - n) <= 1 for w, n in zip(web_ink, native_ink))
            and best[1:] == (0, 0)
            and best[0] <= 1.5
        )
        lines.append((top, web_ink, native_ink, best[1:], best[0], passes))
    return lines


def compare(web_shot, native_shot, diff, boxes):
    a = np.asarray(Image.open(web_shot).convert("RGB"), dtype=np.int16)
    b = np.asarray(Image.open(native_shot).convert("RGB"), dtype=np.int16)
    if a.shape != b.shape:
        sys.exit(f"size {a.shape[1]}x{a.shape[0]} vs {b.shape[1]}x{b.shape[0]}")
    d = np.abs(a - b).max(axis=2)
    dimmed = (b * 0.35).astype(np.uint8)
    dimmed[d > 8] = [255, 60, 60]
    Image.fromarray(dimmed).save(diff)
    outside = np.ones(d.shape, dtype=bool)
    for x, y, w, h in boxes:
        outside[y : y + h, x : x + w] = False
    return 100 * (d <= 8).mean(), 100 * (d[outside] <= 24).mean(), int((d > 8).sum()), int(d[outside].max())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("scene")
    args = parser.parse_args()
    out = NATIVE / "target" / "gpui-parity" / "r" / args.scene
    out.mkdir(parents=True, exist_ok=True)
    for old in out.iterdir():
        if old.is_file():
            old.unlink()
    pictures(out)
    shots = web(args.scene, out), native(args.scene, out)
    within_8, within_24, failing, largest = compare(*shots, out / "diff.png", text_boxes(args.scene))
    lines = compare_lines(*shots, text_lines(args.scene))
    for top, web_ink, native_ink, shift, mean, passes in lines:
        print(f"  line at {top}: ink {web_ink} / {native_ink}, best shift {shift}, mean {mean:.2f}"
              f"{'' if passes else '  FAIL'}")
    whole = all(line[-1] for line in lines) if lines else within_8 >= 99.0
    verdict = "PASS" if whole and within_24 >= 99.9 else "FAIL"
    print(
        f"{args.scene}: {within_8:.3f}% within 8, {failing} failing; outside text {within_24:.3f}% within 24, "
        f"largest {largest}: {verdict}"
    )
    print(out)
    sys.exit(0 if verdict == "PASS" else 1)


if __name__ == "__main__":
    main()
