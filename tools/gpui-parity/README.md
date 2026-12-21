# tools/gpui-parity

Tools that compare the native GPUI build of Nemora with the web build, surface by surface. The reference is a photograph of 3.0.5 on a copy of a profile with the clock stopped; a surface passes when its boxes, its colours and at least 99% of its pixels match, text being measured by its lines and not by its glyphs. This file says how to run each tool and what it holds a surface to.

| File | What it does |
|---|---|
| `dump-layout.js` | Runs inside the web build and returns every visible element's box in device pixels with its computed styles, and every text node's line boxes. `tools/redesign/shots.mjs --dump-layout` runs it after each shot |
| `compare.py`, `text_shift.py` | The pixel axis and the text shift of a native shot against the reference (below) |
| `make-golden.py` | The reference as the per-pixel median of three passes (below) |
| `r_scene.py`, `r_scenes/` | One renderer item photographed in Edge and in GPUI and compared (below) |
| `films.mjs`, `films.py` | The motion frames: the same moments of the same motion in 3.0.5 and in the native build (below) |
| `hidden.py` | Runs a program with its windows on a desktop nobody sees, so a check does not take the focus |
| `sweep.py`, `native.toml` | Every surface of `surfaces.toml` and of the further sets drawn natively and compared with its reference (below) |
| `matrix.mjs` | The web stand's shots of the further sets: window sizes, accents, frame shades, the accent from the cover |
| `openers.mjs` | The context menus and dialogs, opened in 3.0.5 by the same steps of the mouse as natively (below) |
| `report.py` | The last sweep on one page: reference, native shot and difference, those that fail first (below) |
| `trace.mjs`, `trace.json` | The state trace: steps of the mouse and the keys and what 3.0.5 says of itself after each, walked natively by `tests/trace.rs` (below) |
| `perf.py`, `perf.mjs` | Start, processor and memory of both builds side by side (below) |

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
target\debug\nemora-native.exe --theme dark --profile E:\tmp\nemora-gpui\native-run --fresh-view --set playback.volume.isMuted=true --playing "A Cruel Angel's Thesis (Director's Edit Version)" --capture E:\tmp\nemora-gpui\native\12-songs.dark.png
```

`--capture` writes the third finished frame to the file with `Window::render_to_image` and quits. `--profile` opens a profile folder read-only: give it a copy of the reference profile (`E:\tmp\nemora-gpui-golden\profile`), never the real one. The window follows the view's state saved in the profile (the Songs order, the player); the reference run does not, because its web storage is new and keeps the view's defaults over the profile's copy, so `--fresh-view` starts from the defaults too and `--set playback.volume.isMuted=true` mutes the player as the driver does. `--playing` puts that song in the player bar 40% in, as the reference run does. `--snapped-layout` switches off the fork's fractional layout (`third_party/gpui-pre/NEMORA.md`, F1), to measure what it gives.

With `NEMORA_CAPTURE_REUSED=1` the frames before the shot notify the shell instead of drawing everything anew, so every part GPUI keeps between frames (`third_party/gpui/NEMORA.md`, F33) is reused, and the shot shows what reuse draws. Drawn both ways with `sweep.py` into two folders, the shots of a surface match pixel for pixel when reuse draws it right; a part that keeps a stale height or contents shows up as the difference.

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

`compare.py` is the pixel axis: the share of pixels within 8 per channel, 64 inside the reference's text line boxes, pass at 99.0%; exit code 0 on a pass. `--exclude x,y,w,h` or `--exclude <dump path>` (repeatable) leaves out a part changed on purpose; an element of the layout dump follows the reference at every window size. `--diff` draws the failing pixels red over the dimmed candidate, text boxes outlined in blue. `text_shift.py` finds, for each text line of the reference, the shift of the native shot within ±4 pixels that matches it best, and prints the lines that moved, grouped by shift: the text geometry axis until the native build writes a layout dump of its own.

## Draw and compare every surface

```sh
python tools/gpui-parity/sweep.py E:/tmp/nemora-gpui/native-data.toml
python tools/gpui-parity/sweep.py E:/tmp/nemora-gpui/native-data.toml --only 36k-sound-panel,12-songs@ --themes dark
```

`sweep.py` draws each surface with the native build as `native.toml` says (its run, its arguments, per theme where the two reference shots were taken in different states), on the hidden desktop, muted and without a tray icon, at a priority below normal, and compares it with `compare.py`. It writes `<out>/png/`, `<out>/diff/`, `<out>/sweep.json` (kept between runs, so `--only` updates some rows) and `<out>/sweep.md`, a table of both themes with the count of shots that pass. `--compare-only` compares the pictures already drawn.

The data file is the user's and stays out of the repository: where the references are (the reference of `surfaces.toml` first, then the further sets'), the build, the output folder, the copy of the reference profile for each run, and the values of `native.toml`'s `@names` (titles, ids and searches of the library):

```toml
references = ["E:/tmp/nemora-gpui-golden", "E:/tmp/nemora-gpui-golden-matrix"]
exe = "E:/NemoraReborn/apps/desktop-native/target/debug/nemora-native.exe"
out = "E:/tmp/nemora-gpui/f1"

[runs]
"library" = "E:/tmp/nemora-gpui/native-run"
"empty" = "E:/tmp/nemora-gpui/empty-run"
"lang-de" = "E:/tmp/nemora-gpui/lang/de"

[values]
playing = "<title of the song in the player>"
```

The sets at the end of `native.toml` draw surfaces again as `<surface>@<name>`: window sizes (`--size`), the accents and frame shades (`--set preferences...`), the accent from the cover, the 12 other languages (a run each: a copy of the reference profile whose `settings_shared` row `language` names it) and the scales of Windows (`env = { GPUI_SCALE_FACTOR = ... }`, third_party/gpui/NEMORA.md, F29). Their references come from the web stand:

```sh
node tools/redesign/shots.mjs --exe <3.0.5 build> --source <copy of the reference profile> --label matrix --out E:/tmp/nemora-gpui/m1 --fixed-now 1797163200000 --seed 7 --dump-layout --skip-empty --shots-file tools/gpui-parity/matrix.mjs --only <ids of matrix.mjs>
node tools/redesign/shots.mjs ... --source <copy with the language set> --label lang-de --themes dark --only 12-songs,35-settings-1,05-dialog-shortcuts,05-dialog-confirm,05-dialog-link
node tools/redesign/shots.mjs ... --label scale-1.25 --scale 1.25 --only 01-shell,12-songs
```

The pictures and dumps of the language and scale runs are named `<surface>@<name>.<theme>` when they are copied into the second reference folder. Always pass `--source`: without it the web stand reads the installed Nemora's profile.

## Check the primitive states

```sh
node tools/redesign/shots.mjs --exe <3.0.5 build> --label t1 --out E:\tmp\nemora-gpui --fixed-now 1797163200000 --seed 7 --dump-layout --skip-empty --shots-file tools/gpui-parity/primitive-states.mjs --only <ids>
python tools/gpui-parity/make-golden.py E:\tmp\nemora-gpui\t1 E:\tmp\nemora-gpui\t2 E:\tmp\nemora-gpui\t3 E:\tmp\nemora-gpui-golden-states
python tools/gpui-parity/states.py E:\tmp\nemora-gpui-golden-states E:\tmp\nemora-gpui-golden apps\desktop-native\target\debug\nemora-native.exe E:\tmp\nemora-gpui\native-run <out>
```

`primitive-states.mjs` lists the showcase with each primitive hovered and with the focus 1 to 22 Tabs in, shot without the tooltip layer; the web driver records what its input reached in `input/`, which `make-golden.py` does not carry: copy one pass's `input/` folder into the reference. `states.py` shoots the same input natively (`--input hover:X,Y`, `--input tab:N`) and passes a state when the dialog passes and the primitive's region fails in at most 1% of its pixels more than in the rest state.

## Check one renderer item

```sh
cd apps/desktop-native
cargo build --features parity --example r_scenes
python ../../tools/gpui-parity/r_scene.py r8
python ../../tools/gpui-parity/r_scene.py r2
python ../../tools/gpui-parity/r_scene.py r4
python ../../tools/gpui-parity/r_scene.py r3
python ../../tools/gpui-parity/r_scene.py r12
python ../../tools/gpui-parity/r_scene.py r12-zh
```

Each thing the renderer had to learn for the web view's look gets a scene twice: `r_scenes/<scene>.html` for Edge and the same scene in `apps/desktop-native/examples/r_scenes.rs` for GPUI, 800 × 600 at 100% scale, Geologica from `assets/fonts`. `r_scene.py` writes the scene's pictures, photographs Edge headless and the example, and compares: a pass needs 99% of all pixels within 8 per channel and, outside the text boxes the page lists in `<meta name="text-boxes">`, 99.9% within 24. The second test is what catches a missing feature: without the rounded mask the R8 scene still has 99.4% of its pixels within 8. Scenes: `r8` (rounded mask), `r2` (backdrop blur at 4, 8 and 12 px, and the menus' 26 px with saturate 1.7). `r4` (the web view's own gradients: the hero mask's gradient as a fill, welcome card, genre tile, cover glow, ambient glow, moment card, controls fade, sleeve edge, compact disc). `r3` (CSS `filter` on pictures and a shape: the hero, the sleeve reflection, the mini player's cover, `brightness-50`, `grayscale`, the SongGuessr glow, an unclipped blurred picture). `r12` (lines in Japanese, Chinese, Korean, Arabic, Hebrew, Hindi, Thai, Russian, Greek and symbols in the view's font stack, and four plaintext paragraphs: two right to left, one left to right, one aligned to the left) and `r12-zh` (the same page with `<html lang="zh-CN">`, whose stack puts the Chinese font first) are mostly anti-aliasing, so they pass line by line (`<meta name="text-lines">`): each line's ink within 1 px of Edge's at both ends, matching best unshifted, mean difference at most 1.5. The native side runs on a desktop of its own (`hidden.py`). Shots and the difference go to `apps/desktop-native/target/gpui-parity/r/<scene>/`.

## Compare motion

`films.mjs` lists what moves in 3.0.5: how to bring the view there, what sets the motion going and at which moments to look. `shots.mjs` stops every animation at each of them and photographs it:

```sh
node tools/redesign/shots.mjs --label films --out E:\tmp\nemora-gpui\films \
  --fixed-now 1797163200000 --seed 7 --films-file tools/gpui-parity/films.mjs --only page-forward
```

`films.py` sets the same motion going in the native build with its `--input` steps (`FILMS`), stops the clock of `motion.rs` at the same moment (`--motion <ms>`) and compares the two frames:

```sh
python tools/gpui-parity/films.py E:/tmp/nemora-gpui/films/films/film E:/tmp/nemora-gpui/films/native --only page-forward
```

The stand's native window has no player; a film of the player bar tells it what the player would answer (`--input player:play`, `player:like`, `player:<title>`). Its windows are drawn on a hidden desktop (`hidden.py`). A moving frame has no layout dump, so it is held to the frame at rest of the same film, not to the 99.0 % of a still surface.

What follows the scrolling or the mouse rather than time is a film with `still: true`: `shots.mjs` runs its `go`, waits `at` ms and photographs the page as it stands, with no animation to stop. Its hover comes from `input` (`[{ hover: '.album-sleeve' }]`). The web view is shot at a zoom of 0.95 (`css::ZOOM`), so a page scrolled by 60 CSS pixels there is the native window's `wheel:57`.

## Open menus and dialogs as a user does

```sh
node tools/redesign/shots.mjs --exe <3.0.5 debug build> --source <copy of the reference profile> --label openers --out <dir> --fixed-now 1797163200000 --seed 7 --dump-layout --skip-empty --shots-file tools/gpui-parity/openers.mjs --only menu-song-card,dialog-add-folders
```

Each entry of `openers.mjs` is a setup and the native build's own steps (`menu:X,Y`, `click:X,Y`, `key:...`), which `native.toml` repeats under the same id, so both builds reach the menu or dialog the same way. Copy the pictures and dumps into the second reference folder (`E:/tmp/nemora-gpui-golden-matrix`) and draw them with `sweep.py --only <ids>`. No step may reach a button that changes the user's files: the stand's profile is a copy, but its songs are the real ones.

A dialog that 3.0.5 fills from the system (the folders a picker returned) gets its data in the page: `window.api` cannot be replaced, but its parts can (`window.api.folderData.getFolderStructures`), and the setup puts the original back after the dialog is open. A script's `button.click()` in a 3.0.5 `<dialog>` carries the point 0,0 and closes the dialog as a click outside it would; the setups send a `MouseEvent` at the button's centre instead, and take the focus off the button afterwards so no focus ring or tooltip is in the picture.

## Put the last sweep on one page

```sh
python tools/gpui-parity/report.py E:/tmp/nemora-gpui/native-data.toml
```

Writes `<out>/report.html`: a row a shot with the reference, the native picture, the difference and the numbers, those that fail first. The page shows the user's library and stays out of the repository.

## Walk the state trace

`tests/trace.rs` walks the steps of `trace.json` in the native build over the three songs of the native tests and compares what the window says of itself after every step (page and search, player shape, song, liked, playing, place in it, volume and mute, repeat, shuffle, rate, theme, an open dialog, the number of chosen songs) with what 3.0.5 said. Steps where the native build goes another way on purpose are in its `OTHERWISE`, with the reason:

```sh
cd apps/desktop-native
cargo test --features parity --test trace
```

To shoot the trace of 3.0.5 again: the ignored test leaves its profile on disk and prints where it is, and the web stand walks `trace.mjs` over a copy of it:

```sh
cargo test --features parity --test trace the_songs_are_left_for_the_web_build -- --ignored --nocapture
node tools/redesign/shots.mjs --exe <3.0.5 debug build> --source <the printed profile> --label trace --out <dir> --fixed-now 1797163200000 --seed 7 --skip-empty --trace tools/gpui-parity/trace.mjs
```

and copy `<dir>/trace.json` over `tools/gpui-parity/trace.json`. Both stands let go of every key they press (a key up after each key down): GPUI presses a focused button on the key's way up, so a stand that sends only key downs never reaches what a keyboard user reaches.

## Measure start, processor and memory

```sh
cd apps/desktop-native && cargo build --release
python tools/gpui-parity/perf.py --native apps/desktop-native/target/release/nemora-native.exe --web E:/tmp/nemora-gpui-golden/exe/nemora.exe --source E:/tmp/nemora-gpui-golden/profile --out E:/tmp/nemora-gpui/perf
```

Both builds run on the hidden desktop on muted copies of the reference profile. Measured over the process and every process it starts: the time to the first frame and to Home with its covers (told apart by the number of colours in a picture of the window, more than 1000 and more than 20 000), the processor over 10 s at rest on Home and 10 s while a song plays, and the private bytes and working set at rest. Writes `<out>/perf.json` and prints a table. The frame rate is not measured: Windows does not compose a desktop nobody sees. The 3.0.5 build here is the debug one of the reference, so its start is slower than a release's would be.
