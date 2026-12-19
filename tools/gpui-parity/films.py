"""The motion frames of the GPUI parity check (docs/gpui/03-parity.md, section 8).

    python tools/gpui-parity/films.py <films> <out> [--exe nemora-native.exe] [--profile folder]
        [--only dialog-in,menu-in] [--themes dark,light]

<films> holds what `shots.mjs --films-file tools/gpui-parity/films.mjs` shot of 3.0.5:
`<id>.<ms>.<theme>.png`. For each of them the native build sets the same motion going with its
`--input` and stands still at that moment (`--motion`); the pictures go to <out>.

Prints the share of pixels within 8 and within 64 of the reference for every moment. A moving
frame has no layout dump to find its texts with, so it is held to the frame at rest: no moment may
fall behind that one by more than BEHIND. The room is for two layers on their way through each
other, which Chromium adds up (`plus-lighter`) and the native view lays one over the other.
"""

import argparse
import sys
from pathlib import Path

import numpy as np
from PIL import Image

from hidden import App

BEHIND = (5.0, 2.0)
SONG = "A Cruel Angel's Thesis (Director's Edit Version)"
# From Songs to Artists and to Songs again. The last click takes the focus off the sidebar.
SONGS = ("click:100,170", "click:100,137", "click:1000,120")
# What leads to the motion; the last step sets it going.
FILMS = {
    "dialog-in": ["key:ctrl-/"],
    "dialog-out": ["key:ctrl-/", "key:escape"],
    # Where 3.0.5's stand opens the menu of the third row: its frames put the corner at 476, 279.
    "menu-in": ["menu:476,279"],
    "menu-out": ["menu:476,279", "key:escape"],
    "sound-panel-in": ["click:1383,863"],
    "sound-panel-out": ["click:1383,863", "click:1383,863"],
    "page-forward": ["click:100,170", "click:1000,120", "key:alt-left", "key:alt-right"],
    "page-back": [*SONGS, "key:alt-left"],
    # The stand's window has no player: the bar is told what it would answer.
    # The window stays as it is; the lyrics come in while the clock stands.
    "full-in": ["shape:full", "wait:600"],
    "full-out": ["shape:full", "wait:600", "shape:normal"],
    # The first album card, from the page of albums.
    "hero-flight": ["click:100,205", "wait:800", "click:323,238"],
    "to-queue": ["menu:489.9,280.5", "wait:400", "click:575,413"],
    # The web is shot at a zoom of .95 (`css::ZOOM`): its 60 CSS px are 57 of the window.
    "settle-60": ["hover:800,600", "wheel:57"],
    "settle-120": ["hover:800,600", "wheel:114"],
    "hero-leave": ["click:100,239", "wait:900", "click:450,250", "wait:900", "hover:800,600", "wheel:142.5"],
    "disc-out": ["click:100,70", "wait:1200", "hover:397,190", "wait:900"],
    "mix-turn": ["click:100,70", "wait:1200", "hover:1256,138", "wait:900"],
    # The box of the first folder, over Folders (PAGES, PROMPTS).
    "folder-uncheck": ["hover:426,411", "click:426,411"],
    "heart-press": ["player:like"],
    "play-press": ["player:play"],
    # The cover's tone is read in the background: it comes in while the clock stands.
    "track-change": ["player:A Bitter End", "wait:600"],
}


# The page a film starts on when it is not Songs, and the dialog open over it.
PAGES = {"folder-uncheck": "Folders"}
PROMPTS = {"folder-uncheck": "add-folders"}


def shares(reference, candidate):
    pictures = [np.asarray(Image.open(path).convert("RGB")).astype(np.int16) for path in (reference, candidate)]
    if pictures[0].shape != pictures[1].shape:
        return 0.0, 0.0
    off = np.abs(pictures[0] - pictures[1]).max(axis=2)
    return tuple(float((off <= most).mean()) * 100 for most in (8, 64))


def main():
    root = Path(__file__).resolve().parents[2]
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("films", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--exe", type=Path, default=root / "apps/desktop-native/target/debug/nemora-native.exe")
    parser.add_argument("--profile", default="E:/tmp/nemora-gpui/native-run")
    parser.add_argument("--only", default="")
    parser.add_argument("--themes", default="dark,light")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    failed = False
    for name in filter(None, args.only.split(",")) if args.only else FILMS:
        for theme in args.themes.split(","):
            frames = sorted(args.films.glob(f"{name}.*.{theme}.png"))
            found = []
            for frame in frames:
                at = int(frame.name.split(".")[1])
                out = args.out / frame.name
                out.unlink(missing_ok=True)
                steps = [part for step in FILMS[name] for part in ("--input", step)]
                line = [args.exe, "--theme", theme, "--profile", args.profile, "--fresh-view"]
                line += ["--set", "playback.volume.isMuted=true", "--open", PAGES.get(name, "Songs"), "--playing", SONG]
                line += ["--prompt", PROMPTS[name]] if name in PROMPTS else []
                App([str(part) for part in [*line, *steps, "--motion", at, "--capture", out]]).wait(60)
                found.append((at, *shares(frame, out)) if out.exists() else (at, 0.0, 0.0))
            if not found:
                print(f"{name} {theme}: no reference")
                failed = True
                continue
            is_late = any(max(at[part] for at in found) - min(at[part] for at in found) > most
                          for part, most in zip((1, 2), BEHIND))
            failed |= is_late
            said = "  ".join(f"{at} ms {near:.2f}/{far:.2f}" for at, near, far in found)
            print(f"{'LATE' if is_late else 'ok  '} {name} {theme}: {said}", flush=True)
    sys.exit(failed)


if __name__ == "__main__":
    main()
