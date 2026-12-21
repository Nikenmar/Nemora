#!/usr/bin/env node
/**
 * Two builds of Nemora measured from outside and driven from inside: 3.0.6, the last with a web view
 * (WebView2), and 3.1.0, drawn by the native GPUI build. The first benchmark (Nora 3.1.0 against
 * Nemora 2.0, docs/benchmark.md) ran this harness for 25 minutes; this one asks about 5.
 *
 *   node tools/bench/bench.mjs prepare --root <folder> [--source <music folder>]... [--large 0]
 *   node tools/bench/bench.mjs run     --root <folder> [--quick] [--muted] [--only web|native] [--phases scan,session]
 *   node tools/bench/bench.mjs report  --root <folder>
 *
 * ONE FOLDER HOLDS EVERYTHING. `prepare` fills it with the whole collection as hard links (`--large
 * N` caps it); `run` gives every launch a fresh subfolder and starts the app with
 * `--bench=<subfolder>`, which both builds understand: profile, view state, logs, temp files all stay
 * inside it. Deleting the folder removes every trace.
 *
 * TWO KINDS OF LAUNCH, two of each per build, alternating:
 *  - scan: the library added to an empty profile, until the songs are listed and the CPU is quiet.
 *    The first good one becomes the profile every session starts from.
 *  - session: what a person does in a sitting, each figure over its own window of time: the window
 *    starting, a while at rest, the pages and a search, a song with the window open, minimized and
 *    hidden in the tray, and the change to the next song.
 *
 * `--quick --muted` checks the harness itself, on a folder of its own (`prepare --large 300`): one
 * launch of each kind, the sessions muted, so it can run on a hidden desktop without a sound; the
 * playing figures are not taken.
 *
 * THE RULES, each one paid for by an earlier, wrong benchmark (vault: nemora/BenchmarkHarness):
 *  - Both sides take the same steps: the web view runs tools/bench/app/bench.ts, the native build
 *    apps/desktop-native/src/bench.rs, which takes each step through the window's own navigation,
 *    search field, player and library, and times a page the same way: to the frame after the one
 *    that drew its first item.
 *  - Every number comes from Windows, not from the app: the window on screen, CPU (processor cycles),
 *    memory, I/O and GPU time of the WHOLE process tree, sound from the audio session peak meter and
 *    the device's recorded output. Frame and page times are the one exception.
 *  - A playing window with no sound is discarded, never averaged.
 *  - Memory is the private working set (what Task Manager shows), the median over a window at the
 *    same age for both builds, not a peak caught at a lucky moment.
 *  - The real profiles are fingerprinted around every launch; any change stops the benchmark.
 *  - Launches alternate between the builds, so drift (heat, background work) hits both alike, and
 *    each waits for the machine to be quiet first.
 */
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import os from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { launch, openSampler } from './lib/launch.mjs';
import { createGuard, runningPlayers } from './lib/guard.mjs';
import { buildLibraries, installedMusicFolders } from './lib/library.mjs';
import { quietAt, reduce } from './lib/metrics.mjs';
import { writeReport } from './lib/report.mjs';

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const argv = process.argv.slice(2);
const command = argv[0];
const option = (name, fallback = null) => {
  const i = argv.indexOf(`--${name}`);
  return i > -1 ? argv[i + 1] : fallback;
};
const options = (name) => argv.flatMap((a, i) => (a === `--${name}` ? [argv[i + 1]] : []));
const flag = (name) => argv.includes(`--${name}`);

const rootArg = option('root');
if (!command || !rootArg) {
  console.error('usage: node tools/bench/bench.mjs prepare|run|report --root <folder> [options]');
  process.exit(1);
}
const ROOT = resolve(rootArg);
const CONFIG = join(ROOT, 'bench.json');

/** The newest file in `dir` whose name matches. */
function newest(dir, pattern) {
  if (!existsSync(dir)) return null;
  const files = readdirSync(dir)
    .filter((f) => pattern.test(f))
    .map((f) => join(dir, f))
    .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
  return files[0] ?? null;
}

function defaultApps() {
  // 3.0.6 built from its tag (`git worktree add E:/tmp/nemora-306 v3.0.6-stable`, then
  // `npx tauri build` in apps/desktop): the release, with the hooks every build carries.
  const web = 'E:/tmp/nemora-306/target/release';
  const native = join(REPO, 'apps/desktop-native/target/release');
  return {
    web: {
      label: 'Nemora 3.0.6',
      runtime: 'WebView2',
      exe: join(web, 'nemora.exe'),
      installer: newest(join(web, 'bundle/nsis'), /^Nemora_.*-setup\.exe$/),
      // The installer places the binary and its uninstaller; the binary is the whole program.
      installed: join(web, 'nemora.exe')
    },
    native: {
      label: 'Nemora 3.1.0',
      runtime: 'GPUI',
      exe: join(native, 'nemora-native.exe'),
      // Built without the MCP server, as the web build's bundle is: `tools/release/installer.py
      // --mcp none --out <root>/installer`.
      installer: newest(join(ROOT, 'installer'), /^Nemora_.*-setup\.exe$/),
      installed: join(native, 'nemora-native.exe')
    }
  };
}

// ---------------------------------------------------------------------------------------------
// prepare

async function prepare() {
  mkdirSync(ROOT, { recursive: true });
  let sources = options('source');
  if (!sources.length) sources = await installedMusicFolders();
  if (!sources.length) throw new Error('no music folder found; pass --source <folder>');
  const count = Number(option('count', 200));
  const large = Number(option('large', 0));
  const seed = Number(option('seed', 20261019));
  const lib = buildLibraries({ root: ROOT, sources, count, large, seed });
  const config = {
    createdAt: new Date().toISOString(),
    seed,
    libraries: {
      small: { dir: lib.small.dir, tracks: lib.small.tracks },
      large: { dir: lib.large.dir, tracks: lib.large.tracks }
    },
    play: lib.play,
    transition: lib.transition,
    queries: lib.queries,
    apps: defaultApps(),
    runs: { scan: 2, session: 2 }
  };
  writeFileSync(CONFIG, JSON.stringify(config, null, 2));
  const placed = (l) => `${l.tracks.length} tracks (${l.linked} linked, ${l.copied} copied)`;
  // The sample is only where the songs to play and the search terms are chosen; they are in the
  // library too, under the same names.
  console.log(`library: ${placed(lib.large)}; ${lib.available} available`);
  console.log(`playback tracks: ${Object.entries(lib.play).map(([f, n]) => `${f}: ${n}`).join(', ') || 'none found'}`);
  console.log(
    `transition: ${lib.transition ? `${lib.transition.from} -> ${lib.transition.to}` : 'no pair found, the phase is skipped'}`
  );
  if (!lib.screened) console.log('  WARNING: ffmpeg not found, tracks were not checked for quiet passages');
  console.log(`search terms: ${lib.queries.join(', ')}`);
  for (const [key, app] of Object.entries(config.apps)) {
    console.log(`${key}: ${app.exe} ${existsSync(app.exe) ? '' : '(MISSING)'}`);
  }
  console.log(`\nwrote ${CONFIG}; edit it to change builds or run counts, then: run --root ${ROOT}`);
}

// ---------------------------------------------------------------------------------------------
// run

function fileVersion(exe) {
  return (
    spawnSync('powershell', ['-NoProfile', '-Command', `(Get-Item '${exe}').VersionInfo.FileVersion`], {
      encoding: 'utf8'
    }).stdout?.trim() || null
  );
}

function sizeOf(path) {
  if (!path || !existsSync(path)) return null;
  const stat = statSync(path);
  if (!stat.isDirectory()) return stat.size;
  let total = 0;
  for (const entry of readdirSync(path, { withFileTypes: true, recursive: true })) {
    if (entry.isFile()) total += statSync(join(entry.parentPath ?? entry.path, entry.name)).size;
  }
  return total;
}

/** The whole machine's CPU use over `ms`, as a percentage of all its cores. */
async function machineBusy(ms = 1_000) {
  const total = () =>
    os.cpus().reduce(
      (acc, cpu) => {
        const t = cpu.times;
        acc.idle += t.idle;
        acc.all += t.user + t.nice + t.sys + t.idle + t.irq;
        return acc;
      },
      { idle: 0, all: 0 }
    );
  const a = total();
  await sleep(ms);
  const b = total();
  return (1 - (b.idle - a.idle) / Math.max(1, b.all - a.all)) * 100;
}

/**
 * Waits until the machine is quiet, so an indexer or an update in the background does not land in
 * one build's numbers. The launch before has exited by then, so one quiet second is enough. Gives up
 * after 30 s and says so.
 */
async function waitForQuiet(limit = 6) {
  const started = Date.now();
  let busy = 0;
  while (Date.now() - started < 30_000) {
    busy = await machineBusy();
    if (busy < limit) return { quiet: true, busy, waitedMs: Date.now() - started };
  }
  return { quiet: false, busy, waitedMs: Date.now() - started };
}

/** The processor's rated frequency in Hz: Windows counts a process's cycles at it. */
function ratedHz() {
  const out = spawnSync('reg', ['query', 'HKLM\\HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0', '/v', '~MHz'], {
    encoding: 'utf8'
  }).stdout;
  const mhz = Number.parseInt(out?.match(/0x[0-9a-f]+/i)?.[0] ?? '', 16);
  return Number.isFinite(mhz) && mhz > 0 ? mhz * 1e6 : null;
}

/**
 * Discord's presence off in a run's profile, as in every profile of the stand: a release build
 * carries its application id, so a Discord running on the machine would add a second program's work
 * to one build's figures and show the run to the user's friends.
 */
async function discordOff(profile) {
  const { DatabaseSync } = await import('node:sqlite');
  const db = new DatabaseSync(join(profile, 'nemora.db'));
  try {
    const row = db.prepare("select value from settings_shared where key = 'preferences'").get();
    const preferences = row ? JSON.parse(row.value) : {};
    preferences.enableDiscordRPC = false;
    const text = JSON.stringify(preferences);
    if (row) db.prepare("update settings_shared set value = ? where key = 'preferences'").run(text);
    else {
      const by = db.prepare('select updated_by from settings_shared limit 1').get()?.updated_by ?? 'bench';
      db.prepare("insert into settings_shared (key, value, updated_at, updated_by) values ('preferences', ?, ?, ?)").run(
        text,
        Date.now(),
        by
      );
    }
  } finally {
    db.close();
  }
}

/** Mutes a check's profile, as the stand's copies are muted (`perf.copy_profile`). */
async function mute(profile) {
  const { DatabaseSync } = await import('node:sqlite');
  const db = new DatabaseSync(join(profile, 'nemora.db'));
  try {
    const row = db.prepare("select value from settings_device where key = 'view.playback'").get();
    if (!row) throw new Error(`${profile} keeps no playback state to mute`);
    const value = JSON.parse(JSON.parse(row.value));
    value.volume = { ...(value.volume ?? {}), isMuted: true };
    db.prepare("update settings_device set value = ? where key = 'view.playback'").run(JSON.stringify(JSON.stringify(value)));
  } finally {
    db.close();
  }
}

/** The windows of time a session is measured over, from the process start or from a change. */
const REST = { fromMs: 10_000, forMs: 6_000 };
const LISTEN = { settleMs: 1_500, openMs: 6_000, backgroundMs: 4_000 };

function phases(config, { quick, muted, hz }) {
  const pageOrder = ['Songs', 'Albums', 'Artists', 'Genres', 'Playlists', 'Home'];
  const again = ['Albums', 'Artists', 'Genres', 'Playlists', 'Home', 'Songs'];
  const runs = (key) => (quick ? 1 : (config.runs[key] ?? 0));
  const library = config.libraries.large.dir;
  const at = (name) => join(library, name);

  return [
    {
      key: 'scan',
      runs,
      // A profile opened once and closed, as by someone who started the app before adding music.
      seed: (app) => join(ROOT, 'blank', app),
      timeoutMs: 20 * 60_000,
      scenario: () => ({
        library,
        steps: [
          { do: 'home' },
          // The song list is on screen while the library is built, as it would be for a person.
          { do: 'goto', page: 'Songs' },
          { do: 'addFolder', expect: config.libraries.large.tracks.length },
          { do: 'waitSignal', name: 'continue', timeoutMs: 15 * 60_000 },
          { do: 'quit' }
        ]
      }),
      // The scan is over when the songs are listed and the CPU has gone quiet (covers, colours).
      tick: () => {
        let finishedAt = null;
        return {
          onTick: ({ marks, events, signal }) => {
            if (finishedAt) return;
            const listed = marks.find((m) => m.name === 'scan-listed')?.at;
            if (!listed) return;
            const quiet = quietAt(events, listed);
            if (quiet) {
              finishedAt = quiet;
              signal('continue');
            }
          },
          finishedAt: () => finishedAt
        };
      },
      reduce: (result, ctx) => reduce.scan(result, ctx)
    },
    {
      key: 'session',
      runs,
      // The recorded output tells a dropout from a quiet note, and measures the gap between songs.
      capture: true,
      seed: (app) => join(ROOT, 'base', app),
      timeoutMs: 4 * 60_000,
      scenario: () => ({
        library,
        steps: [
          { do: 'ready' },
          // At rest until its window has passed: `ready` comes long before the window begins.
          { do: 'wait', ms: REST.fromMs + REST.forMs },
          ...pageOrder.map((page) => ({ do: 'page', page, label: `${page} (first)` })),
          ...again.map((page) => ({ do: 'page', page, label: `${page} (again)` })),
          { do: 'page', page: 'Search', label: 'Search' },
          ...config.queries.map((query) => ({ do: 'typeSearch', query })),
          { do: 'page', page: 'Songs', label: 'Songs (for scrolling)' },
          { do: 'scroll', ms: quick ? 2_000 : 3_000 },
          { do: 'wait', ms: 1_500 },
          { do: 'play', path: at(config.play.flac) },
          { do: 'wait', ms: LISTEN.settleMs + LISTEN.openMs + 1_000 },
          { do: 'window', state: 'minimized' },
          { do: 'wait', ms: LISTEN.settleMs + LISTEN.backgroundMs + 500 },
          { do: 'window', state: 'hidden' },
          { do: 'wait', ms: LISTEN.settleMs + LISTEN.backgroundMs + 500 },
          { do: 'window', state: 'shown' },
          { do: 'wait', ms: 1_000 },
          ...(config.transition
            ? [
                {
                  do: 'transition',
                  from: at(config.transition.from),
                  to: at(config.transition.to),
                  tailSec: 4
                },
                { do: 'wait', ms: 500 }
              ]
            : []),
          { do: 'quit' }
        ]
      }),
      reduce: (result) => reduce.session(result, { rest: REST, listen: LISTEN, hz, muted })
    }
  ];
}

function saveRaw(raw) {
  mkdirSync(join(ROOT, 'results'), { recursive: true });
  writeFileSync(join(ROOT, 'results', 'raw.json'), JSON.stringify(raw, null, 2));
}

async function run() {
  if (!existsSync(CONFIG)) throw new Error(`no ${CONFIG}; run prepare first`);
  const config = JSON.parse(readFileSync(CONFIG, 'utf8'));
  if (!config.libraries?.large) throw new Error(`${CONFIG} has no library; run prepare again`);
  if (!config.play?.flac) throw new Error('no FLAC track to play was found by prepare');
  const quick = flag('quick');
  const muted = flag('muted');
  const only = option('only');
  const wanted = option('phases')?.split(',') ?? null;
  const appKeys = Object.keys(config.apps).filter((key) => !only || key === only);

  for (const key of appKeys) {
    if (!existsSync(config.apps[key].exe)) throw new Error(`missing build for ${key}: ${config.apps[key].exe}`);
  }
  for (const name of [config.play.flac, config.transition?.from, config.transition?.to].filter(Boolean)) {
    if (!existsSync(join(config.libraries.large.dir, name))) throw new Error(`the library has no ${name}`);
  }
  const running = runningPlayers();
  if (running.length) {
    throw new Error(
      `close every Nemora first (the tray too); running now:\n  ${running.join('\n  ')}\n` +
        'They would share the machine with the measurement, and the guard could not tell their writes from a leak.'
    );
  }
  // The library's tracks are hard links to the user's files: a change to one is a change to theirs.
  const guard = createGuard([config.libraries.large.dir]);
  const hz = ratedHz();

  const raw = {
    startedAt: new Date().toISOString(),
    quick,
    muted,
    machine: {
      cpu: os.cpus()[0]?.model?.trim(),
      cores: os.cpus().length,
      memoryBytes: os.totalmem(),
      windows: os.release(),
      hz
    },
    windows: { rest: REST, listen: LISTEN },
    library: {
      tracks: config.libraries.large.tracks.length,
      play: config.play,
      transition: config.transition,
      queries: config.queries
    },
    apps: Object.fromEntries(
      appKeys.map((key) => {
        const app = config.apps[key];
        return [
          key,
          {
            label: app.label,
            runtime: app.runtime,
            version: fileVersion(app.exe),
            installerBytes: sizeOf(app.installer),
            installedBytes: sizeOf(app.installed)
          }
        ];
      })
    ),
    launches: []
  };
  saveRaw(raw);

  const all = phases(config, { quick, muted, hz }).filter((phase) => !wanted || wanted.includes(phase.key));
  const failed = new Set();
  const record = (entry) => {
    raw.launches.push(entry);
    saveRaw(raw);
    if (!entry.isolation.ok) {
      console.log('ISOLATION BROKEN');
      console.log(
        [...entry.isolation.escaped.map((e) => `outside the folder: ${e.join(' ')}`), ...entry.isolation.leaks].join('\n')
      );
      throw new Error('stopped: a run reached outside its folder');
    }
  };

  // One sampler for every launch of a kind: compiling one takes seconds.
  const samplers = {};
  const samplerFor = async (capture) => (samplers[capture] ??= await openSampler(capture));
  try {
    // The profile every scan starts from: the build opened once on an empty profile and closed.
    if (all.some((phase) => phase.key === 'scan')) {
      for (const key of appKeys) {
        const name = `prime-${key}`;
        const dir = join(ROOT, 'blank', key);
        process.stdout.write(`${name.padEnd(34)} `);
        const result = await launch({
          app: { key, exe: config.apps[key].exe },
          dir,
          seed: null,
          scenario: { steps: [{ do: 'home' }, { do: 'wait', ms: 2_000 }, { do: 'quit' }] },
          timeoutMs: 2 * 60_000,
          guard,
          sampler: await samplerFor(false)
        });
        const ok = result.outcome === 'done';
        if (ok) await discordOff(join(dir, 'profile'));
        record({
          phase: 'prime',
          variant: null,
          app: key,
          run: 1,
          outcome: result.outcome,
          isolation: result.isolation,
          metrics: { ok, prime: true }
        });
        console.log(ok ? 'ok' : `FAILED (${result.outcome})`);
        if (!ok) failed.add(key);
        await sleep(1_000);
      }
    }

    for (const phase of all) {
      if (phase.key === 'session' && muted) {
        for (const key of appKeys) if (existsSync(phase.seed(key))) await mute(join(phase.seed(key), 'profile'));
      }
      const count = phase.runs(phase.key);
      for (let i = 0; i < count; i += 1) {
        // Alternate who goes first, so drift does not always land on the same build.
        const order = i % 2 === 0 ? appKeys : [...appKeys].reverse();
        for (const key of order) {
          const seed = phase.seed(key);
          if (failed.has(key) || !existsSync(seed)) continue;
          const app = { key, exe: config.apps[key].exe };
          const name = `${phase.key}-${key}-${i + 1}`;
          const dir = join(ROOT, 'runs', name);
          process.stdout.write(`${name.padEnd(34)} `);
          const machine = await waitForQuiet();
          const tick = phase.tick?.(key);
          const result = await launch({
            app,
            dir,
            seed,
            scenario: phase.scenario(),
            timeoutMs: phase.timeoutMs,
            guard,
            onTick: tick?.onTick,
            capture: phase.capture === true,
            sampler: await samplerFor(phase.capture === true)
          });
          result.finishedAt = tick?.finishedAt() ?? null;
          if (phase.key === 'scan') result.profileBytes = (sizeOf(join(dir, 'profile')) ?? 0) + (sizeOf(join(dir, 'webview')) ?? 0);
          writeFileSync(join(dir, 'events.jsonl'), result.events.map((e) => JSON.stringify(e)).join('\n'));

          const metrics = result.outcome === 'done' ? phase.reduce(result, { app: key }) : { ok: false };
          const entry = {
            phase: phase.key,
            variant: null,
            app: key,
            run: i + 1,
            // Every window of a session is counted from it, so the launch can be reduced again.
            spawnedAt: result.spawnedAt,
            outcome: result.outcome,
            forced: result.forced,
            machine,
            isolation: result.isolation,
            error: result.marks.find((m) => m.name === 'error')?.data,
            metrics
          };
          record(entry);
          const why = entry.error?.message ?? metrics.reason ?? result.outcome;
          const note = machine.quiet ? '' : ` (machine busy: ${machine.busy.toFixed(1)} %)`;
          console.log(`${metrics.ok ? 'ok' : `DISCARDED (${why})`}${note}`);

          if (phase.key === 'scan') {
            const base = join(ROOT, 'base', key);
            if (metrics.ok && !existsSync(base)) {
              // The first good scan becomes the library every session starts from.
              mkdirSync(base, { recursive: true });
              for (const part of ['profile', 'webview']) {
                if (existsSync(join(dir, part))) cpSync(join(dir, part), join(base, part), { recursive: true });
              }
            }
          }
          await sleep(1_000);
        }
      }
    }
  } finally {
    for (const sampler of Object.values(samplers)) await sampler.stop();
  }

  raw.finishedAt = new Date().toISOString();
  saveRaw(raw);
  const out = writeReport(ROOT, raw);
  const minutes = (Date.parse(raw.finishedAt) - Date.parse(raw.startedAt)) / 60_000;
  console.log(`\nwrote ${out} (${minutes.toFixed(1)} min)`);
}

// ---------------------------------------------------------------------------------------------

try {
  if (command === 'prepare') await prepare();
  else if (command === 'run') await run();
  else if (command === 'report') {
    const raw = JSON.parse(readFileSync(join(ROOT, 'results', 'raw.json'), 'utf8'));
    console.log(`wrote ${writeReport(ROOT, raw)}`);
  } else throw new Error(`unknown command ${command}`);
} catch (error) {
  console.error(`\n${error.message}`);
  process.exit(1);
}
