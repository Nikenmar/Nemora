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
- `--dump-layout` writes `<out>/<label>/layout/<surface>.<theme>.json` next to `<out>/<label>/png/<surface>.<theme>.png`.

All three only act in a `--bench` run of the app, which the driver always starts; the installed Nemora and its profile are never touched.

## Photograph the native build

The native app is a Cargo workspace of its own with its own toolchain (`apps/desktop-native/rust-toolchain.toml`), so build it from its folder:

```sh
cd apps/desktop-native
cargo build --features parity
target\debug\nemora-native.exe --theme dark --capture E:\tmp\nemora-gpui\native\probe.dark.png
```

`--capture` writes the third finished frame to the file with `Window::render_to_image` and quits.
