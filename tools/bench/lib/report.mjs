/** The results as a table a person reads: medians over the good runs, with their spread and count. */
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { median, spread } from './metrics.mjs';

const MB = 1024 * 1024;
const fmt = {
  ms: (v) =>
    v == null ? '–' : v >= 10_000 ? `${(v / 1000).toFixed(1)} s` : v >= 1000 ? `${(v / 1000).toFixed(2)} s` : `${Math.round(v)} ms`,
  mb: (v) => (v == null ? '–' : v >= 10 * 1024 * MB ? `${(v / 1024 / MB).toFixed(1)} GB` : `${Math.round(v / MB)} MB`),
  pct: (v) => (v == null ? '–' : `${v.toFixed(2)} %`),
  s: (v) => (v == null ? '–' : `${v.toFixed(1)} s`),
  n: (v) => (v == null ? '–' : `${Math.round(v)}`),
  fps: (v) => (v == null ? '–' : `${v.toFixed(0)}`)
};

/** How many times better B is than A, for a metric where lower is better (or higher, when `up`). */
function ratio(a, b, up = false) {
  if (a == null || b == null) return '';
  if (a === 0 && b === 0) return 'same';
  if (a === 0 || b === 0) return up ? (b > a ? 'better' : 'worse') : b < a ? 'better' : 'worse';
  const r = up ? b / a : a / b;
  if (Math.abs(r - 1) < 0.05) return 'same';
  return r > 1 ? `${r.toFixed(r >= 10 ? 0 : 1)}× better` : `${(1 / r).toFixed(1)}× worse`;
}

export function writeReport(root, raw) {
  const apps = Object.keys(raw.apps);
  const [a, b] = apps;
  const good = (phase, app) =>
    raw.launches.filter((l) => l.phase === phase && l.app === app && l.metrics?.ok).map((l) => l.metrics);

  const rows = [];
  const section = (title) => rows.push({ title });
  const row = (label, pick, format, { phase, up = false, total = false } = {}) => {
    const values = Object.fromEntries(apps.map((app) => [app, phase ? good(phase, app).map(pick) : [pick(raw.apps[app])]]));
    const known = (app) => values[app].filter((v) => v != null);
    // A rare event (a dropout in one run of two) is the finding; a median would read it as none.
    const med = Object.fromEntries(
      apps.map((app) => [app, total ? (known(app).length ? known(app).reduce((s, v) => s + v, 0) : null) : median(values[app])])
    );
    if (apps.every((app) => med[app] == null)) return;
    const cell = (app) => {
      const s = spread(values[app]);
      const count = known(app).length;
      if (med[app] == null) return '–';
      if (total) return `${format(med[app])} <sub>in ${count} runs</sub>`;
      if (!phase || count < 2 || !s) return format(med[app]);
      return `${format(med[app])} <sub>${format(s.min)}–${format(s.max)}, n=${count}</sub>`;
    };
    rows.push({ label, cells: apps.map(cell), ratio: b ? ratio(med[a], med[b], up) : '' });
  };
  const scan = { phase: 'scan' };
  const session = { phase: 'session' };
  const rest = raw.windows?.rest;
  const listen = raw.windows?.listen;
  const seconds = (ms) => `${Math.round(ms / 1000)} s`;

  section('Install');
  row('Installer download', (x) => x.installerBytes, fmt.mb);
  row('Installed on disk (the program, without the MCP server beside it; WebView2 comes with Windows)', (x) => x.installedBytes, fmt.mb);

  section(`Building the library: ${raw.library?.tracks ?? '?'} tracks added to an empty profile`);
  row('Songs listed', (m) => m.listedMs, fmt.ms, scan);
  row('Everything done (covers, colours)', (m) => m.finishedMs, fmt.ms, scan);
  row('CPU time spent', (m) => m.cpuSeconds, fmt.s, scan);
  row('RAM at its peak', (m) => m.peakPrivateWorkingSet, fmt.mb, scan);
  row('Written to disk', (m) => m.bytesWritten, fmt.mb, scan);
  row('Profile on disk afterwards', (m) => m.profileBytes, fmt.mb, scan);
  row('Interface meanwhile: frames over 33 ms', (m) => m.frames?.longFrames, fmt.n, scan);
  row('Interface meanwhile: longest frame', (m) => m.frames?.maxMs, fmt.ms, scan);

  section('Starting with that library');
  row('Window on screen', (m) => m.windowMs, fmt.ms, session);
  row('Ready (library loaded, home page on screen)', (m) => m.readyMs, fmt.ms, session);
  if (rest) {
    row(`CPU time in the first ${seconds(rest.fromMs)}`, (m) => m.startCpuSeconds, fmt.s, session);
    row(`Read from disk in the first ${seconds(rest.fromMs)}`, (m) => m.startBytesRead, fmt.mb, session);
    row(`Written to disk in the first ${seconds(rest.fromMs)}`, (m) => m.startBytesWritten, fmt.mb, session);
  }
  row('Processes', (m) => m.rest.processes, fmt.n, session);

  section(rest ? `At rest, ${seconds(rest.fromMs)} to ${seconds(rest.fromMs + rest.forMs)} after the start` : 'At rest');
  row('RAM in use', (m) => m.rest.privateWorkingSet, fmt.mb, session);
  row('CPU', (m) => m.rest.cpuPercent, fmt.pct, session);
  row('GPU', (m) => m.rest.gpuPercent, fmt.pct, session);
  row('Video memory', (m) => m.rest.gpuMemory, fmt.mb, session);

  section('Using it');
  const labels = [
    ...new Set(
      good('session', a)
        .concat(b ? good('session', b) : [])
        .flatMap((m) => Object.keys(m.pages))
        .filter((label) => !label.includes('for scrolling'))
    )
  ];
  for (const label of labels) row(`Open ${label}`, (m) => m.pages[label], fmt.ms, session);
  row('Search: typing to results painted (with the pause each waits for typing to stop: 250 ms in 3.0.6, 120 ms in 3.1.0)', (m) => m.searchMs, fmt.ms, session);
  row('Song list scroll, frames per second', (m) => m.scroll?.fps, fmt.fps, { ...session, up: true });
  row('Song list scroll, frames over 33 ms', (m) => m.scroll?.longFrames, fmt.n, session);
  row('Song list scroll, 95th percentile frame', (m) => m.scroll?.p95Ms, fmt.ms, session);
  row('CPU time for all of it', (m) => m.browse?.cpuSeconds, fmt.s, session);
  row('RAM at its peak', (m) => m.browse?.peakPrivateWorkingSet, fmt.mb, session);
  row('Video memory afterwards', (m) => m.browse?.gpuMemory, fmt.mb, session);

  section('Playing FLAC (sound confirmed by the Windows audio meter)');
  row('Sound starts after the click', (m) => m.startMs, fmt.ms, session);
  row('CPU, window open', (m) => m.open?.cpuPercent, fmt.pct, session);
  row('GPU, window open', (m) => m.open?.gpuPercent, fmt.pct, session);
  row('RAM, window open', (m) => m.open?.privateWorkingSet, fmt.mb, session);
  row('CPU, window minimized', (m) => m.minimized?.cpuPercent, fmt.pct, session);
  row('CPU, hidden in the tray', (m) => m.tray?.cpuPercent, fmt.pct, session);
  row('RAM, hidden in the tray', (m) => m.tray?.privateWorkingSet, fmt.mb, session);
  const dropouts = (m) =>
    ['open', 'minimized', 'tray'].reduce((sum, w) => (m[w]?.dropouts ? (sum ?? 0) + m[w].dropouts.count : sum), null);
  row('Dropouts: silences of 2 ms or more in the recorded output, all runs together', dropouts, fmt.n, { ...session, total: true });
  row('Silence between two queued songs (recorded output; under 2 ms reads as none)', (m) => m.transition?.gapMs, fmt.ms, session);

  const name = (app) => [raw.apps[app].label, raw.apps[app].runtime].filter(Boolean).join(', ');
  const head = `| | ${apps.map((app) => `${name(app)} <sub>${raw.apps[app].version ?? ''}</sub>`).join(' | ')} | |`;
  const lines = [
    `# ${apps.map(name).join(' vs ')}`,
    '',
    `Measured ${raw.startedAt}${raw.quick ? ' (QUICK: one run each, not for publishing)' : ''}${raw.muted ? ' (MUTED: a check of the harness, no sound figures)' : ''} on ${raw.machine.cpu}, ${raw.machine.cores} threads, ${Math.round(raw.machine.memoryBytes / 1024 ** 3)} GB, Windows ${raw.machine.windows}.`,
    'Medians over the good runs; small print is the range and the run count. CPU is a percentage of one core, from the processor cycles the whole process tree ran; GPU the time the graphics card\u2019s 3D engines spent on the tree\u2019s work, as a percentage of one engine; RAM the private working set of the whole tree; video memory its dedicated memory on the graphics card; disk figures all I/O the tree did (both builds run offline).',
    '',
    head,
    `|---|${apps.map(() => '---:').join('|')}|---|`
  ];
  for (const r of rows) {
    if (r.title) lines.push(`| **${r.title}** | ${apps.map(() => '').join(' | ')} | |`);
    else lines.push(`| ${r.label} | ${r.cells.join(' | ')} | ${r.ratio} |`);
  }

  const measured = raw.launches.filter((l) => l.phase !== 'prime');
  const discarded = measured.filter((l) => !l.metrics?.ok);
  lines.push('', `## Runs: ${measured.length - discarded.length} good, ${discarded.length} discarded`);
  for (const l of discarded) {
    lines.push(`- ${l.phase}${l.variant ? ` ${l.variant}` : ''} ${l.app} #${l.run}: ${l.error?.message ?? l.metrics?.reason ?? l.outcome}`);
  }
  const busy = measured.filter((l) => l.machine && !l.machine.quiet);
  if (busy.length) {
    lines.push('', `Started on a busy machine (kept, but worth a look): ${busy.map((l) => `${l.phase} ${l.variant ?? ''} ${l.app} #${l.run} (${l.machine.busy.toFixed(1)} %)`).join(', ')}.`);
  }
  if (raw.library?.queries?.length) lines.push('', `Search terms: ${raw.library.queries.join(', ')}.`);
  for (const note of raw.notes ?? []) lines.push('', note);

  const out = join(root, 'results', 'report.md');
  writeFileSync(out, `${lines.join('\n')}\n`);
  return out;
}
