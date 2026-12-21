# Nemora 3.0.6, WebView2 vs Nemora 3.1.0, GPUI

How it was measured, and how to run it again: [tools/bench/README.md](../tools/bench/README.md). Both builds ran on the visible desktop with nothing else running, offline, on copies of an empty profile and on the same 1799-track library; 3.0.6 is the `v3.0.6-stable` tag built for release, with one change to the benchmark's own runner (the search box moved to the title bar in 3.0). The earlier benchmark, Nora 3.1.0 against Nemora 2.0, is [benchmark.md](benchmark.md).

![Nemora 3.0.6 against 3.1.0](../resources/features/benchmark-native.png)

Measured 2026-12-21T14:22:50.018Z on Intel(R) Core(TM) i7-14700KF, 28 threads, 32 GB, Windows 10.0.26200.
Medians over the good runs; small print is the range and the run count. CPU is a percentage of one core, from the processor cycles the whole process tree ran; GPU the time the graphics card’s 3D engines spent on the tree’s work, as a percentage of one engine; RAM the private working set of the whole tree; video memory its dedicated memory on the graphics card; disk figures all I/O the tree did (both builds run offline).

| | Nemora 3.0.6, WebView2 <sub>3.0.6-stable</sub> | Nemora 3.1.0, GPUI <sub>3.1.0-stable</sub> | |
|---|---:|---:|---|
| **Install** |  |  | |
| Installer download | 39 MB | 22 MB | 1.8× better |
| Installed on disk (the program; WebView2 comes with Windows) | 109 MB | 105 MB | same |
| **Building the library: 1799 tracks added to an empty profile** |  |  | |
| Songs listed | 4.59 s <sub>4.53 s–4.65 s, n=2</sub> | 3.81 s <sub>3.80 s–3.83 s, n=2</sub> | 1.2× better |
| Everything done (covers, colours) | 4.74 s <sub>4.61 s–4.86 s, n=2</sub> | 4.22 s <sub>4.22 s–4.23 s, n=2</sub> | 1.1× better |
| CPU time spent | 110.1 s <sub>110.1 s–110.2 s, n=2</sub> | 108.2 s <sub>107.7 s–108.6 s, n=2</sub> | same |
| RAM at its peak | 426 MB <sub>426 MB–426 MB, n=2</sub> | 385 MB <sub>380 MB–389 MB, n=2</sub> | 1.1× better |
| Written to disk | 57 MB <sub>56 MB–57 MB, n=2</sub> | 52 MB <sub>52 MB–52 MB, n=2</sub> | 1.1× better |
| Profile on disk afterwards | 60 MB <sub>59 MB–60 MB, n=2</sub> | 53 MB <sub>53 MB–53 MB, n=2</sub> | 1.1× better |
| Interface meanwhile: frames over 33 ms | 0 <sub>0–0, n=2</sub> | 0 <sub>0–0, n=2</sub> | same |
| Interface meanwhile: longest frame | 7 ms <sub>6 ms–9 ms, n=2</sub> | 7 ms <sub>7 ms–7 ms, n=2</sub> | same |
| **Starting with that library** |  |  | |
| Window on screen | 984 ms <sub>980 ms–988 ms, n=2</sub> | 244 ms <sub>239 ms–248 ms, n=2</sub> | 4.0× better |
| Ready (library loaded, home page on screen) | 984 ms <sub>980 ms–988 ms, n=2</sub> | 253 ms <sub>250 ms–255 ms, n=2</sub> | 3.9× better |
| CPU time in the first 10 s | 2.0 s <sub>1.8 s–2.2 s, n=2</sub> | 0.5 s <sub>0.4 s–0.5 s, n=2</sub> | 4.1× better |
| Read from disk in the first 10 s | 26 MB <sub>26 MB–26 MB, n=2</sub> | 19 MB <sub>18 MB–19 MB, n=2</sub> | 1.4× better |
| Written to disk in the first 10 s | 13 MB <sub>13 MB–13 MB, n=2</sub> | 0 MB <sub>0 MB–0 MB, n=2</sub> | 658× better |
| Processes | 7 <sub>7–7, n=2</sub> | 1 <sub>1–1, n=2</sub> | 7.0× better |
| **At rest, 10 s to 16 s after the start** |  |  | |
| RAM in use | 146 MB <sub>145 MB–146 MB, n=2</sub> | 37 MB <sub>37 MB–37 MB, n=2</sub> | 3.9× better |
| CPU | 0.47 % <sub>0.47 %–0.47 %, n=2</sub> | 0.70 % <sub>0.70 %–0.71 %, n=2</sub> | 1.5× worse |
| GPU | 0.00 % <sub>0.00 %–0.00 %, n=2</sub> | 0.00 % <sub>0.00 %–0.00 %, n=2</sub> | same |
| Video memory | 82 MB <sub>81 MB–82 MB, n=2</sub> | 31 MB <sub>31 MB–31 MB, n=2</sub> | 2.6× better |
| **Using it** |  |  | |
| Open Songs (first) | 355 ms <sub>352 ms–357 ms, n=2</sub> | 35 ms <sub>34 ms–36 ms, n=2</sub> | 10× better |
| Open Albums (first) | 355 ms <sub>355 ms–355 ms, n=2</sub> | 21 ms <sub>20 ms–21 ms, n=2</sub> | 17× better |
| Open Artists (first) | 356 ms <sub>355 ms–357 ms, n=2</sub> | 19 ms <sub>19 ms–20 ms, n=2</sub> | 18× better |
| Open Genres (first) | 417 ms <sub>415 ms–420 ms, n=2</sub> | 15 ms <sub>14 ms–15 ms, n=2</sub> | 29× better |
| Open Playlists (first) | 359 ms <sub>357 ms–361 ms, n=2</sub> | 15 ms <sub>15 ms–15 ms, n=2</sub> | 23× better |
| Open Home (first) | 22 ms <sub>22 ms–22 ms, n=2</sub> | 10 ms <sub>10 ms–10 ms, n=2</sub> | 2.2× better |
| Open Albums (again) | 83 ms <sub>56 ms–111 ms, n=2</sub> | 14 ms <sub>14 ms–14 ms, n=2</sub> | 5.9× better |
| Open Artists (again) | 50 ms <sub>50 ms–50 ms, n=2</sub> | 21 ms <sub>21 ms–21 ms, n=2</sub> | 2.4× better |
| Open Genres (again) | 41 ms <sub>39 ms–44 ms, n=2</sub> | 18 ms <sub>15 ms–21 ms, n=2</sub> | 2.3× better |
| Open Playlists (again) | 33 ms <sub>33 ms–33 ms, n=2</sub> | 16 ms <sub>15 ms–16 ms, n=2</sub> | 2.1× better |
| Open Home (again) | 22 ms <sub>22 ms–22 ms, n=2</sub> | 10 ms <sub>10 ms–10 ms, n=2</sub> | 2.2× better |
| Open Songs (again) | 44 ms <sub>44 ms–44 ms, n=2</sub> | 20 ms <sub>20 ms–20 ms, n=2</sub> | 2.2× better |
| Open Search | 322 ms <sub>322 ms–322 ms, n=2</sub> | 10 ms <sub>9 ms–10 ms, n=2</sub> | 33× better |
| Search: typing to results painted (with the pause each waits for typing to stop: 250 ms in 3.0.6, 120 ms in 3.1.0) | 275 ms <sub>274 ms–277 ms, n=2</sub> | 142 ms <sub>142 ms–142 ms, n=2</sub> | 1.9× better |
| Song list scroll, frames per second | 180 <sub>180–180, n=2</sub> | 180 <sub>180–180, n=2</sub> | same |
| Song list scroll, frames over 33 ms | 0 <sub>0–0, n=2</sub> | 0 <sub>0–0, n=2</sub> | same |
| Song list scroll, 95th percentile frame | 6 ms <sub>6 ms–6 ms, n=2</sub> | 6 ms <sub>6 ms–6 ms, n=2</sub> | 1.1× worse |
| CPU time for all of it | 4.6 s <sub>4.3 s–4.9 s, n=2</sub> | 1.7 s <sub>1.6 s–1.9 s, n=2</sub> | 2.7× better |
| RAM at its peak | 305 MB <sub>299 MB–312 MB, n=2</sub> | 79 MB <sub>79 MB–79 MB, n=2</sub> | 3.9× better |
| Video memory afterwards | 136 MB <sub>133 MB–140 MB, n=2</sub> | 52 MB <sub>52 MB–52 MB, n=2</sub> | 2.6× better |
| **Playing FLAC (sound confirmed by the Windows audio meter)** |  |  | |
| Sound starts after the click | 58 ms <sub>56 ms–60 ms, n=2</sub> | 36 ms <sub>27 ms–45 ms, n=2</sub> | 1.6× better |
| CPU, window open | 1.75 % <sub>1.59 %–1.91 %, n=2</sub> | 1.49 % <sub>1.47 %–1.50 %, n=2</sub> | 1.2× better |
| GPU, window open | 0.06 % <sub>0.04 %–0.08 %, n=2</sub> | 0.06 % <sub>0.06 %–0.06 %, n=2</sub> | same |
| RAM, window open | 307 MB <sub>304 MB–310 MB, n=2</sub> | 74 MB <sub>73 MB–75 MB, n=2</sub> | 4.1× better |
| CPU, window minimized | 1.67 % <sub>1.45 %–1.89 %, n=2</sub> | 1.42 % <sub>1.40 %–1.45 %, n=2</sub> | 1.2× better |
| CPU, hidden in the tray | 1.41 % <sub>1.39 %–1.43 %, n=2</sub> | 0.55 % <sub>0.55 %–0.55 %, n=2</sub> | 2.6× better |
| RAM, hidden in the tray | 238 MB <sub>237 MB–240 MB, n=2</sub> | 70 MB <sub>69 MB–71 MB, n=2</sub> | 3.4× better |
| Dropouts: silences of 2 ms or more in the recorded output, all runs together | 0 <sub>in 2 runs</sub> | 0 <sub>in 2 runs</sub> | same |
| Silence between two queued songs (recorded output; under 2 ms reads as none) | 0 ms <sub>0 ms–0 ms, n=2</sub> | 0 ms <sub>0 ms–0 ms, n=2</sub> | same |

## Runs: 8 good, 0 discarded

Search terms: three words taken from the library's file names, the same for both builds.

Recovered: the sessions’ dropout and song-change rows. The sampler announced its capture once, before the first launch, and dropped the line between launches, so every session first read as unrecorded; the capture ran throughout (each session holds silences only it reports, and no capture error). The sessions were reduced again from their saved events with the line put back; every other figure came out the same.
