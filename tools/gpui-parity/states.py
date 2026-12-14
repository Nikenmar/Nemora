"""Compares the native build's primitive states with the web build's (docs/gpui/03-parity.md, section 7).

    python tools/gpui-parity/states.py <states reference> <reference> <nemora-native.exe> <profile> <out>

<states reference> is the reference of the surfaces in `primitive-states.mjs` (make-golden.py over
three passes of shots.mjs, with the `input/` folder of one pass copied in); <reference> is the main
one, for the rest state (00-primitives). Each state is shot natively with the same input: the
mouse at the centre of the element the web driver hovered (its box is in CSS pixels; the view is
zoomed to 0.95), or the same number of Tabs. Two regions are compared: the primitive, its box
grown by 6 px so the outline is in it, and the whole dialog. A state passes when the dialog
passes (compare.py's 99%) and the primitive's region fails in at most 1% of its pixels more than
the same region fails in the rest state (00-primitives against the main reference): the region is
small and mostly the primitive's label, which the rest state already counts, so the state is held
to what it adds. The last Tab of the set leaves the web page (the focus goes to the browser), which the
native build does not do: Tab counts whose web shot has nothing focused are skipped and listed.
"""

import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from compare import compare  # noqa: E402

ZOOM = 0.95
GROW = 6.0
# The share of the primitive's region a state may fail in beyond what the rest state fails in.
ALLOWANCE = 0.01
DIALOG = "body/div[0]/div[0]/dialog[1]"
THEMES = ("dark", "light")
# The state the web run starts from (shots.mjs): its new web storage keeps the view's defaults, the
# driver mutes the player and plays this song paused 40% in.
RUN = ["--fresh-view", "--set", "playback.volume.isMuted=true", "--playing", "A Cruel Angel's Thesis (Director's Edit Version)"]


def native_shot(exe, profile, theme, inputs, out):
    command = [str(exe), "--theme", theme, "--profile", str(profile), *RUN, "--prompt", "showcase"]
    for step in inputs:
        command += ["--input", step]
    command += ["--capture", str(out)]
    subprocess.run(command, check=True, capture_output=True, timeout=300)


def region(box):
    x, y, w, h = (v * ZOOM for v in (box["x"], box["y"], box["width"], box["height"]))
    return [x - GROW, y - GROW, w + 2 * GROW, h + 2 * GROW]


def main():
    if len(sys.argv) != 6:
        raise SystemExit(__doc__)
    states, reference, exe, profile, out = (Path(a) for a in sys.argv[1:])
    out.mkdir(parents=True, exist_ok=True)
    rows, skipped, failed = [], [], 0
    for theme in THEMES:
        rest = out / f"00-primitives.{theme}.png"
        native_shot(exe, profile, theme, [], rest)
        rest_ref = reference / "png" / f"00-primitives.{theme}.png"
        rest_layout = reference / "layout" / f"00-primitives.{theme}.json"
        for record in sorted((states / "input").glob(f"*.{theme}.json")):
            surface = record.name[: -len(f".{theme}.json")]
            data = json.loads(record.read_text(encoding="utf-8"))
            if surface.startswith("00-primitives-hover-"):
                box = data["box"]
                cx = (box["x"] + box["width"] / 2) * ZOOM
                cy = (box["y"] + box["height"] / 2) * ZOOM
                inputs = [f"hover:{cx:.2f},{cy:.2f}"]
            else:
                if data["focused"] is None:
                    skipped.append(f"{surface}.{theme}")
                    continue
                box = data["focused"]["box"]
                inputs = [f"tab:{int(surface.rsplit('-', 1)[1])}"]
            shot = out / f"{surface}.{theme}.png"
            native_shot(exe, profile, theme, inputs, shot)
            ref = states / "png" / f"{surface}.{theme}.png"
            layout = states / "layout" / f"{surface}.{theme}.json"
            area = region(box)
            local = compare(ref, shot, str(layout), str(out / f"{surface}.{theme}.diff.png"), area)
            dialog = compare(ref, shot, str(layout), None, None, DIALOG)
            baseline = compare(rest_ref, rest, str(rest_layout), None, area)
            x, y, w, h = area
            allowed = baseline["failing_pixels"] + ALLOWANCE * w * h
            ok = local["failing_pixels"] <= allowed and dialog["pass"]
            failed += not ok
            rows.append(
                f"{surface:40} {theme:5} primitive {local['failing_pixels']:4} failing"
                f" (rest {baseline['failing_pixels']:4}, allowed {allowed:6.1f})  dialog {dialog['within']:7.3f}%  {'PASS' if ok else 'FAIL'}"
            )
            print(rows[-1], flush=True)
    print(f"\n{len(rows) - failed} of {len(rows)} pass")
    if skipped:
        print("skipped (nothing focused on the web):", ", ".join(skipped))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
