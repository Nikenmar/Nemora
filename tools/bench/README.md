# Benchmark: Nemora 3.0.6 (WebView2) against Nemora 3.1.0 (GPUI)

One folder per benchmark. Everything a run writes goes into it, and nothing else on the machine is
touched; deleting the folder removes every trace. A run takes about five minutes.

```text
node tools/bench/bench.mjs prepare --root E:\NemoraBench\2026-12   # link the collection, write bench.json
node tools/bench/bench.mjs run     --root E:\NemoraBench\2026-12   # about 5 min
node tools/bench/bench.mjs report  --root E:\NemoraBench\2026-12   # rebuild results\report.md from raw.json
node tools/bench/card.mjs          --root E:\NemoraBench\2026-12 --out resources/features/benchmark-native.png
```

`card.mjs` draws the benchmark card of [docs/benchmark-native.md](../../docs/benchmark-native.md) (without `--out`, `results\benchmark.png` in the run
folder). It needs `npm install` in `tools/bench` once (satori, resvg) and Python with fontTools to
cut the app's Geologica into static ttf weights; the harness itself runs on Node alone (24 or later: `node:sqlite`).

Close every Nemora first, the tray icon included; `run` refuses to start otherwise. Close anything
else that plays sound too: a session during which another app adds sound to the device loses its
dropout and song-change figures. Apps that only record the desktop audio (OBS, Discord) are
recognised as mirrors and do not count, but OBS still costs CPU that both builds then share. The
sessions play out loud, and the windows open on the desktop as they would for a person: leave the
machine alone for the five minutes.

`prepare` takes `--large` (0, the default, for the whole collection), `--count` (the sample the songs
to play and the search terms are chosen from, 200 by default) and `--source` (music folders; by
default those of the installed Nemora).

## Checking the harness

```text
node tools/bench/bench.mjs prepare --root E:\NemoraBench\check --large 300
node tools/bench/bench.mjs run     --root E:\NemoraBench\check --quick --muted
```

One launch of each kind, the sessions muted, so the check can run on a hidden desktop
(`tools/gpui-parity/hidden.py`) without a sound or a window in the way; the playing figures are not
taken, and the report says so. Its folder is not for a real run: its profiles are muted.

## What runs where

- **The apps carry the hooks.** Both builds take `--bench=<folder>`, which moves their profile,
  view state, logs and temp files into that folder, turns off what would reach outside it (update
  checks, autostart, the agent pipe, the single-instance hand-off to an installed copy, the 1.x
  import), keeps both OFFLINE, and runs a scenario. Offline because a request to the internet is
  noise in every figure, and an asymmetry whenever one side gets an answer the other does not.
  - Shared: `crates/nemora-shell/src/bench.rs` (the folder, the marks, the scenario file).
  - Web: `apps/desktop/src-tauri/src/bench.rs`, `apps/desktop/src/platform/api/bench.ts`, and
    `app/bench.ts` copied into the view (`nemora/apply-hooks.py`, `app/bridge.py`). It opens pages,
    types searches, scrolls, links the library folder, plays, queues and seeks through the view's
    own `App` callbacks.
  - Native: `apps/desktop-native/src/bench.rs` takes the same steps through the window's own
    navigation, title-bar search field, player and library, and writes the same marks with the same
    data.
- **The same clock for a page in both.** A page is timed to the frame after the one that drew its
  first item (a song row, a card; for Home and Search the page itself): `requestAnimationFrame` in
  the view, `Window::on_next_frame` in the native window. A typed search includes the pause each
  build waits for typing to stop, 250 ms in 3.0.6 and 120 ms in 3.1.0; the report says so on the
  row.
- **One instrument outside both.** `lib/sampler.ps1` watches the process tree from Windows: when the
  window becomes visible; CPU as processor cycles (exact at idle, where process times advance in
  15.6 ms ticks) and as process times; private working set and I/O of every process in the tree; the
  time the GPU's 3D engines spent on the tree's work and its dedicated video memory (the counters
  Task Manager shows); the peak meter of the tree's audio sessions and of every other app's. In the
  sessions it also records what the device plays (WASAPI loopback) and reports every silence of
  2 ms or more: the peak meter refreshes only every few tens of ms and reports the loudest moment of
  that period, so a short silence inside music never shows on it. One sampler serves every launch
  of a kind; compiling it takes seconds.

## The run folder

```text
<root>\
  bench.json              builds, run counts, the tracks; edit before `run` if needed
  library-large\          hard links to the collection (copies if on another volume)
  library-small\          the sample the tracks and search terms were chosen from
  blank\<app>\            the empty profile every scan starts from
  base\<app>\             the profile after the first good scan
  runs\<phase>-<app>-N\   one launch: profile, webview, logs, marks, events, bench-env.json
  results\raw.json        every launch, its metrics, discards with their reason
  results\report.md       the table
```

## Launches

| Launch | Starts from | Measures |
|---|---|---|
| prime | nothing | each build opened once on an empty profile and closed; Discord's presence is then turned off in it |
| scan, twice per build | the primed profile | adding the library with the song list on screen: songs listed, everything done, CPU time, peak RAM, bytes written, profile size afterwards, the interface meanwhile |
| session, twice per build | the scanned profile | window on screen, ready; CPU time and disk I/O in the first 10 s; RAM, CPU, GPU and video memory at rest from 10 to 16 s; each page opened twice, the search page, three searches, a 3 s scroll of the song list; a FLAC with the window open (6 s), minimized (4 s) and hidden in the tray (4 s): time to first sound, CPU, GPU, RAM, dropouts; the silence between two queued songs |

Launches alternate between the builds, and each waits until the whole machine is under 6 % CPU (a
launch that never got there is kept and flagged in the report). A playing window in which Windows
hears no sound discards the session. `prepare` chooses the tracks with ffmpeg: the song to play loud
from the first quarter second and never quiet in its first 40 s, so the start of the sound is the
start of the track and any silence in a window is a dropout; the pair for the change ending and
starting loud, so any silence at the change is the player's.

Discord's presence is off in every run's profile: a release build carries its application id, so a
Discord running on the machine would add a second program's work to one build's figures and show
the run to the user's friends.

## Isolation, checked every launch

- `bench-env.json`, written by the app itself, lists every location it writes to; each must lie
  inside the run folder, and the profile and webview folders named there must have been created.
- The real profiles (`%APPDATA%\Nemora`, Nemora's WebView2 folder) and the `nemora` protocol and
  autostart registry keys are fingerprinted before and after; any difference stops the benchmark
  with the list of changes.
- So is the run's library: its tracks are hard links to the user's own files, so a write to one
  would be a write to the original. No step writes to a track; the fingerprint proves it. Deleting
  the run folder removes the links and leaves the originals.
- Only the launched process tree is ever killed, and only if it does not quit by itself.

## Building the two sides

```text
# 3.0.6, the last web build, from its tag; the view's packages are the same as on this branch
git worktree add --detach E:\tmp\nemora-306 v3.0.6-stable
New-Item -ItemType Junction -Path E:\tmp\nemora-306\apps\desktop\node_modules -Target <repo>\apps\desktop\node_modules
copy tools\bench\app\bench.ts E:\tmp\nemora-306\apps\desktop\src\renderer\src\other\bench.ts
cd E:\tmp\nemora-306\apps\desktop && npx tauri build --config <file with {"bundle":{"createUpdaterArtifacts":false}}>

# 3.1.0, the native build with its installer
python tools\release\release.py

# the installer people downloaded, for its size
gh release download v3.0.6-stable --pattern "Nemora_3.0.6-stable_x64-setup.exe" --dir E:\tmp\nemora-306-release
```

The copy of `app/bench.ts` is the one change to the tag: since 3.0 the search box is in the title
bar, and the runner the tag carries still looks for it on the search page. The product code is the
release's.

Take the junction out before the worktree goes: `git worktree remove` follows it and empties this
checkout's `node_modules` (Git for Windows 2.53). `rmdir` without `/s` removes the junction alone.

```text
cmd /c rmdir E:\tmp\nemora-306\apps\desktop\node_modules
git worktree remove --force E:\tmp\nemora-306
```

The first benchmark, Nora 3.1.0 against Nemora 2.0 (docs/benchmark.md), ran an earlier shape of this
harness (commit 15d96835): two library sizes and a launch per figure, about 25 minutes. Nora's hooks
(`nora/apply-patch.py`, `nora/bench-main.ts`) are kept for it.
