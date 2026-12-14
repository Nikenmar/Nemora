# tools/gpui-parity

Tools that compare the native GPUI build of Nemora with the web build, surface by surface. The method, thresholds and surface matrix are in [`docs/gpui/03-parity.md`](../../docs/gpui/03-parity.md); this file says how to run what exists.

| File | What it does |
|---|---|
| `dump-layout.js` | Runs inside the web build and returns every visible element's box in device pixels with its computed styles, and every text node's line boxes. `tools/redesign/shots.mjs --dump-layout` runs it after each shot |

## Photograph the web build with a repeatable frame

Build the web app as the stand expects (`tools/redesign/README.md`), then:

```sh
node tools/redesign/shots.mjs --label golden --out E:\tmp\nemora-gpui \
  --fixed-now 1797163200000 --seed 7 --dump-layout
```

- `--fixed-now <unix ms>` stops the clock in the shell (`NEMORA_BENCH_NOW`, `bench.rs`) and in the view (a script the driver adds before the page's own: `Date` and `Date.now()` return that time);
- `--seed <n>` seeds the shell's draws (`NEMORA_BENCH_SEED`: duel matchmaker, Song Guessr's answer) and the view's `Math.random`;
- `--dump-layout` writes `<out>/<label>/layout/<surface>.<theme>.json` next to `<out>/<label>/png/<surface>.<theme>.png`, for every shot except `07-loading` (the first frame, taken on a timer before the stand is ready, so neither it nor a dump of it repeats).

All three only act in a `--bench` run of the app, which the driver always starts; the installed Nemora and its profile are never touched.

## Photograph the native build

The native app is a Cargo workspace of its own with its own toolchain (`apps/desktop-native/rust-toolchain.toml`), so build it from its folder:

```sh
cd apps/desktop-native
python fonts/make_fonts.py          # once: static font instances into assets/fonts (git ignores them)
cargo build --features parity
target\debug\nemora-native.exe --theme dark --profile E:\tmp\nemora-gpui\native-run --playing "A Cruel Angel's Thesis (Director's Edit Version)" --capture E:\tmp\nemora-gpui\native\12-songs.dark.png
```

`--capture` writes the third finished frame to the file with `Window::render_to_image` and quits. `--profile` opens a profile folder read-only: give it a copy of the reference profile (`E:\tmp\nemora-gpui-golden\profile`), never the real one. `--playing` puts that song in the player bar 40% in, as the reference run does. `--snapped-layout` switches off the fork's fractional layout (`third_party/gpui-pre/NEMORA.md`, F1), to measure what it gives.

## Build the reference from three passes

```sh
python tools/gpui-parity/make-golden.py E:\tmp\nemora-gpui\r1 E:\tmp\nemora-gpui\r2 E:\tmp\nemora-gpui\r3 E:\tmp\nemora-gpui-golden
```

Each shot of the reference is the per-pixel median of its three passes, so the GPU raster that varies from run to run (canvas, blurred backgrounds) settles on the value two passes share. Layout dumps come from the first pass; the script lists the dumps that differ between passes. Every pass starts each surface from the preferences the run found and with no update card (`RESET` in `shots.mjs`), so a surface does not depend on the ones shot before it.

## Compare a native shot with the reference

```sh
python tools/gpui-parity/compare.py <ref.png> <native.png> --layout <ref-layout.json> --diff <diff.png>
python tools/gpui-parity/text_shift.py <ref.png> <native.png> <ref-layout.json>
```

`compare.py` is the pixel axis of `docs/gpui/03-parity.md`, section 5: the share of pixels within 8 per channel, 64 inside the reference's text line boxes, pass at 99.0%; exit code 0 on a pass. `--diff` draws the failing pixels red over the dimmed candidate, text boxes outlined in blue. `text_shift.py` finds, for each text line of the reference, the shift of the native shot within ±4 pixels that matches it best, and prints the lines that moved, grouped by shift: the text geometry axis until the native build writes a layout dump of its own.
