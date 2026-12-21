# Nemora 3.0.6, WebView2 vs Nemora 3.1.0, GPUI

How it was measured, and how to run it again: [tools/bench/README.md](../tools/bench/README.md). Both builds ran on the visible desktop of an otherwise idle PC, offline, on copies of an empty profile and on the same 1799-track library; 3.0.6 is the `v3.0.6-stable` tag built for release, with one change to the benchmark's own runner (the search box moved to the title bar in 3.0). The earlier benchmark, Nora 3.1.0 against Nemora 2.0, is [benchmark.md](benchmark.md).

![Nemora 3.0.6 against 3.1.0](../resources/features/benchmark-native.png)

Measured 2026-12-21T16:50:04.725Z on Intel(R) Core(TM) i7-14700KF, 28 threads, 32 GB, Windows 10.0.26200.
Medians over the good runs; small print is the range and the run count. CPU is a percentage of one core, from the processor cycles the whole process tree ran; GPU the time the graphics card’s 3D engines spent on the tree’s work, as a percentage of one engine; RAM the private working set of the whole tree; video memory its dedicated memory on the graphics card; disk figures all I/O the tree did (both builds run offline).

| | Nemora 3.0.6, WebView2 <sub>3.0.6-stable</sub> | Nemora 3.1.0, GPUI <sub>3.1.0-stable</sub> | |
|---|---:|---:|---|
| **Install** |  |  | |
| Installer download | 49 MB | 32 MB | 1.5× better |
| Installed on disk (the program, without the MCP server beside it; WebView2 comes with Windows) | 109 MB | 106 MB | same |
| **Building the library: 1799 tracks added to an empty profile** |  |  | |
| Songs listed | 4.69 s <sub>4.62 s–4.76 s, n=2</sub> | 2.68 s <sub>2.65 s–2.71 s, n=2</sub> | 1.8× better |
| Everything done (covers, colours) | 4.88 s <sub>4.87 s–4.90 s, n=2</sub> | 3.04 s <sub>3.03 s–3.06 s, n=2</sub> | 1.6× better |
| CPU time spent | 105.2 s <sub>104.1 s–106.3 s, n=2</sub> | 71.1 s <sub>71.0 s–71.3 s, n=2</sub> | 1.5× better |
| RAM at its peak | 470 MB <sub>452 MB–487 MB, n=2</sub> | 401 MB <sub>398 MB–403 MB, n=2</sub> | 1.2× better |
| Written to disk | 56 MB <sub>55 MB–56 MB, n=2</sub> | 52 MB <sub>52 MB–52 MB, n=2</sub> | 1.1× better |
| Profile on disk afterwards | 59 MB <sub>59 MB–59 MB, n=2</sub> | 53 MB <sub>53 MB–53 MB, n=2</sub> | 1.1× better |
| Interface meanwhile: frames over 33 ms | 0 <sub>0–0, n=2</sub> | 0 <sub>0–0, n=2</sub> | same |
| Interface meanwhile: longest frame | 6 ms <sub>6 ms–6 ms, n=2</sub> | 12 ms <sub>11 ms–13 ms, n=2</sub> | 2.1× worse |
| **Starting with that library** |  |  | |
| Window on screen | 941 ms <sub>901 ms–980 ms, n=2</sub> | 253 ms <sub>249 ms–257 ms, n=2</sub> | 3.7× better |
| Ready (library loaded, home page on screen) | 941 ms <sub>901 ms–980 ms, n=2</sub> | 253 ms <sub>249 ms–257 ms, n=2</sub> | 3.7× better |
| CPU time in the first 10 s | 1.8 s <sub>1.8 s–1.8 s, n=2</sub> | 0.4 s <sub>0.4 s–0.4 s, n=2</sub> | 4.6× better |
| Read from disk in the first 10 s | 26 MB <sub>26 MB–27 MB, n=2</sub> | 19 MB <sub>19 MB–19 MB, n=2</sub> | 1.4× better |
| Written to disk in the first 10 s | 13 MB <sub>13 MB–13 MB, n=2</sub> | 0 MB <sub>0 MB–0 MB, n=2</sub> | 674× better |
| Processes | 7 <sub>7–7, n=2</sub> | 1 <sub>1–1, n=2</sub> | 7.0× better |
| **At rest, 10 s to 16 s after the start** |  |  | |
| RAM in use | 147 MB <sub>146 MB–149 MB, n=2</sub> | 37 MB <sub>37 MB–37 MB, n=2</sub> | 4.0× better |
| CPU | 0.76 % <sub>0.69 %–0.82 %, n=2</sub> | 0.14 % <sub>0.13 %–0.14 %, n=2</sub> | 5.5× better |
| GPU | 0.00 % <sub>0.00 %–0.00 %, n=2</sub> | 0.00 % <sub>0.00 %–0.00 %, n=2</sub> | same |
| Video memory | 80 MB <sub>79 MB–82 MB, n=2</sub> | 31 MB <sub>31 MB–31 MB, n=2</sub> | 2.6× better |
| **Using it** |  |  | |
| Open Songs (first) | 354 ms <sub>353 ms–355 ms, n=2</sub> | 36 ms <sub>36 ms–36 ms, n=2</sub> | 9.9× better |
| Open Albums (first) | 352 ms <sub>350 ms–355 ms, n=2</sub> | 16 ms <sub>14 ms–19 ms, n=2</sub> | 22× better |
| Open Artists (first) | 353 ms <sub>350 ms–355 ms, n=2</sub> | 20 ms <sub>20 ms–20 ms, n=2</sub> | 18× better |
| Open Genres (first) | 414 ms <sub>414 ms–414 ms, n=2</sub> | 15 ms <sub>15 ms–16 ms, n=2</sub> | 27× better |
| Open Playlists (first) | 358 ms <sub>358 ms–358 ms, n=2</sub> | 15 ms <sub>14 ms–15 ms, n=2</sub> | 25× better |
| Open Home (first) | 22 ms <sub>22 ms–22 ms, n=2</sub> | 11 ms <sub>10 ms–11 ms, n=2</sub> | 2.1× better |
| Open Albums (again) | 111 ms <sub>111 ms–111 ms, n=2</sub> | 14 ms <sub>13 ms–14 ms, n=2</sub> | 8.0× better |
| Open Artists (again) | 50 ms <sub>50 ms–50 ms, n=2</sub> | 21 ms <sub>21 ms–21 ms, n=2</sub> | 2.4× better |
| Open Genres (again) | 39 ms <sub>39 ms–39 ms, n=2</sub> | 15 ms <sub>15 ms–16 ms, n=2</sub> | 2.5× better |
| Open Playlists (again) | 33 ms <sub>33 ms–33 ms, n=2</sub> | 16 ms <sub>15 ms–16 ms, n=2</sub> | 2.1× better |
| Open Home (again) | 22 ms <sub>22 ms–22 ms, n=2</sub> | 10 ms <sub>9 ms–11 ms, n=2</sub> | 2.2× better |
| Open Songs (again) | 50 ms <sub>50 ms–50 ms, n=2</sub> | 20 ms <sub>20 ms–20 ms, n=2</sub> | 2.5× better |
| Open Search | 322 ms <sub>322 ms–322 ms, n=2</sub> | 10 ms <sub>10 ms–10 ms, n=2</sub> | 33× better |
| Search: typing to results painted (with the pause each waits for typing to stop: 250 ms in 3.0.6, 120 ms in 3.1.0) | 275 ms <sub>274 ms–277 ms, n=2</sub> | 141 ms <sub>140 ms–141 ms, n=2</sub> | 2.0× better |
| Song list scroll, frames per second | 180 <sub>180–180, n=2</sub> | 180 <sub>180–180, n=2</sub> | same |
| Song list scroll, frames over 33 ms | 0 <sub>0–0, n=2</sub> | 0 <sub>0–0, n=2</sub> | same |
| Song list scroll, 95th percentile frame | 6 ms <sub>6 ms–6 ms, n=2</sub> | 6 ms <sub>6 ms–6 ms, n=2</sub> | 1.1× worse |
| CPU time for all of it | 4.8 s <sub>4.7 s–4.9 s, n=2</sub> | 1.5 s <sub>1.4 s–1.6 s, n=2</sub> | 3.1× better |
| RAM at its peak | 308 MB <sub>304 MB–312 MB, n=2</sub> | 81 MB <sub>80 MB–82 MB, n=2</sub> | 3.8× better |
| Video memory afterwards | 141 MB <sub>137 MB–144 MB, n=2</sub> | 52 MB <sub>52 MB–52 MB, n=2</sub> | 2.7× better |
| **Playing FLAC (sound confirmed by the Windows audio meter)** |  |  | |
| Sound starts after the click | 58 ms <sub>57 ms–58 ms, n=2</sub> | 13 ms <sub>12 ms–13 ms, n=2</sub> | 4.6× better |
| CPU, window open | 2.14 % <sub>2.12 %–2.17 %, n=2</sub> | 1.11 % <sub>1.08 %–1.14 %, n=2</sub> | 1.9× better |
| GPU, window open | 0.10 % <sub>0.08 %–0.12 %, n=2</sub> | 0.05 % <sub>0.04 %–0.06 %, n=2</sub> | 2.0× better |
| RAM, window open | 310 MB <sub>309 MB–312 MB, n=2</sub> | 72 MB <sub>71 MB–73 MB, n=2</sub> | 4.3× better |
| CPU, window minimized | 3.66 % <sub>2.39 %–4.92 %, n=2</sub> | 0.66 % <sub>0.58 %–0.74 %, n=2</sub> | 5.6× better |
| CPU, hidden in the tray | 2.19 % <sub>2.11 %–2.26 %, n=2</sub> | 0.66 % <sub>0.57 %–0.75 %, n=2</sub> | 3.3× better |
| RAM, hidden in the tray | 238 MB <sub>232 MB–243 MB, n=2</sub> | 66 MB <sub>66 MB–67 MB, n=2</sub> | 3.6× better |
| Dropouts: silences of 2 ms or more in the recorded output, all runs together | 0 <sub>in 2 runs</sub> | 0 <sub>in 2 runs</sub> | same |
| Silence between two queued songs (recorded output; under 2 ms reads as none) | 0 ms <sub>0 ms–0 ms, n=2</sub> | 0 ms <sub>0 ms–0 ms, n=2</sub> | same |

## Runs: 8 good, 0 discarded

Search terms: three words taken from the library's file names, the same for both builds.
