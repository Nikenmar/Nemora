#!/usr/bin/env node
/**
 * Renders a run's results/raw.json into the README's benchmark card, results/benchmark.png.
 *
 *   cd tools/bench && npm install        # once: satori and resvg
 *   node tools/bench/card.mjs --root E:\bench\2026-10 [--out <file.png>]
 *
 * Deliberately minimal: no title, no methodology. The README and results/report.md carry those in
 * text, where they can be read and corrected; conditions baked into a raster only make it noisy.
 * No number is typed by hand: every value is the median of the good runs in raw.json, as in the
 * report, so the card cannot drift from the measurement.
 *
 * Styled from the app's dark tokens and set in Geologica, so it looks like a page of the player.
 * Satori reads ttf but not woff2, and no variable font, so the app's Geologica is cut once into
 * three static weights (Python fontTools) in <root>/card-fonts. Satori implements flexbox only:
 * every box declares `display: flex`.
 */
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { Resvg } from '@resvg/resvg-js';
import satori from 'satori';

import { median } from './lib/metrics.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const argv = process.argv.slice(2);
const option = (name) => {
  const i = argv.indexOf(`--${name}`);
  return i > -1 ? argv[i + 1] : undefined;
};
const ROOT = option('root');
if (!ROOT) throw new Error('usage: card.mjs --root <benchmark folder> [--out <file.png>]');
const raw = JSON.parse(readFileSync(join(ROOT, 'results', 'raw.json'), 'utf8'));
const [A, B] = Object.keys(raw.apps);

// What each side is built on, for the legend: from raw.json when the run recorded it, as this
// harness's runs do, else the first benchmark's two players.
const RUNTIME = { nora: 'Electron', nemora: 'Tauri' };
const runtime = (app) => raw.apps[app].runtime ?? RUNTIME[app];

/** The median over the good runs of one phase, as the report computes it. */
const of = (app, phase, pick) =>
  median(raw.launches.filter((l) => l.phase === phase && l.app === app && l.metrics?.ok).map((l) => pick(l.metrics)));
const both = (phase, pick) => [of(A, phase, pick), of(B, phase, pick)];

const fmt = {
  mb: (bytes) => (bytes >= 1024 ** 3 ? `${(bytes / 1024 ** 3).toFixed(1)} GB` : `${Math.round(bytes / 1048576)} MB`),
  seconds: (ms) => `${(ms / 1000).toFixed(ms >= 10_000 ? 1 : 2)} s`,
  percent: (value) => `${value.toFixed(2)} %`,
  ms: (ms) => `${Math.round(ms)} ms`
};

/** A page opened the first time in a session: the median over the pages, then over the runs. */
const firstOpen = (m) =>
  median(
    Object.entries(m.pages)
      .filter(([label]) => label.endsWith('(first)'))
      .map(([, ms]) => ms)
  );

const row = (label, [a, b], format) => a != null && b != null && { label, a, b, format };
const rows = [
  // The download rather than the program on disk: the program is one binary of about the same size
  // in both, and the installers are not (both built without the MCP server).
  row('Download size', [raw.apps[A].installerBytes, raw.apps[B].installerBytes], fmt.mb),
  row('Window on screen', both('session', (m) => m.windowMs), fmt.seconds),
  row('Opening a page the first time', both('session', firstOpen), fmt.ms),
  row('RAM at rest', both('session', (m) => m.rest.privateWorkingSet), fmt.mb),
  row('RAM after using every page', both('session', (m) => m.browse?.peakPrivateWorkingSet), fmt.mb),
  row('CPU while a track plays', both('session', (m) => m.open?.cpuPercent), fmt.percent),
  row('CPU while it plays in the tray', both('session', (m) => m.tray?.cpuPercent), fmt.percent),
  row('RAM while a track plays', both('session', (m) => m.open?.privateWorkingSet), fmt.mb),
  row(`Building a ${raw.library.tracks}-track library`, both('scan', (m) => m.finishedMs), fmt.seconds)
].filter(Boolean);

// The app's dark theme, verbatim (`Tokens::dark` in apps/desktop-native/src/theme.rs).
const COLORS = {
  bg: 'rgb(17, 18, 22)', // canvas
  surface: 'rgb(24, 25, 31)', // surface_1
  line: 'rgb(44, 45, 54)',
  text: 'rgb(239, 240, 243)', // ink
  muted: 'rgb(148, 150, 160)', // ink_dim
  first: 'rgb(98, 100, 110)', // ink_faint: the side compared against
  second: 'rgb(99, 151, 241)', // echo: the side measured
  win: 'rgb(46, 165, 92)', // success
  loss: 'rgb(210, 84, 80)' // danger
};

/**
 * A percentage of a tiny base misleads both ways, so past 3x the change is a multiple. Lower is
 * better on every row; a silence gone entirely has no multiple.
 */
const deltaOf = ({ a, b }) => {
  if (a === 0 && b === 0) return { text: 'even', tie: true };
  if (b === 0) return { text: 'gapless', better: true };
  if (a === 0) return { text: 'worse', better: false };
  const change = (b - a) / a;
  if (Math.abs(change) < 0.02) return { text: 'even', tie: true };
  const better = b < a;
  const ratio = b > a ? b / a : a / b;
  if (ratio >= 3) return { text: `${ratio.toFixed(ratio < 10 ? 1 : 0)}x`, better };
  return { text: `${change > 0 ? '+' : ''}${Math.round(change * 100)}%`, better };
};

const h = (type, props = {}, ...children) => ({
  type,
  props: { ...props, children: children.flat().filter((c) => c !== null && c !== false) }
});

const BAR_WIDTH = 330;
const bar = (value, max, color) =>
  h('div', {
    style: {
      display: 'flex',
      width: `${Math.max(4, (value / max) * BAR_WIDTH)}px`,
      height: '12px',
      borderRadius: '6px',
      background: color
    }
  });

const metricRow = (row, index) => {
  const max = Math.max(row.a, row.b) || 1;
  const delta = deltaOf(row);
  const line = (value, color, valueStyle) =>
    h(
      'div',
      { style: { display: 'flex', alignItems: 'center', gap: '14px' } },
      bar(value, max, color),
      h('div', { style: { display: 'flex', fontSize: '15px', ...valueStyle } }, row.format(value))
    );
  return h(
    'div',
    {
      style: {
        display: 'flex',
        alignItems: 'center',
        padding: '16px 30px',
        borderTop: index === 0 ? 'none' : `1px solid ${COLORS.line}`
      }
    },
    h(
      'div',
      { style: { display: 'flex', width: '248px', paddingRight: '18px', fontSize: '18px', fontWeight: 400 } },
      row.label
    ),
    h(
      'div',
      { style: { display: 'flex', flexDirection: 'column', width: '432px', gap: '8px' } },
      line(row.a, COLORS.first, { color: COLORS.muted }),
      line(row.b, COLORS.second, { color: COLORS.text, fontWeight: 500 })
    ),
    h(
      'div',
      {
        style: {
          display: 'flex',
          justifyContent: 'flex-end',
          width: '96px',
          fontSize: '20px',
          fontWeight: 500,
          color: delta.tie ? COLORS.muted : delta.better ? COLORS.win : COLORS.loss
        }
      },
      delta.text
    )
  );
};

const legendDot = (color, label) =>
  h(
    'div',
    { style: { display: 'flex', alignItems: 'center', gap: '10px' } },
    h('div', { style: { display: 'flex', width: '11px', height: '11px', borderRadius: '6px', background: color } }),
    h('div', { style: { display: 'flex', fontSize: '15px', color: COLORS.muted } }, label)
  );
const legendName = (app) => [raw.apps[app].label, runtime(app)].filter(Boolean).join(', ');

const card = h(
  'div',
  {
    style: {
      display: 'flex',
      flexDirection: 'column',
      width: '940px',
      padding: '26px',
      background: COLORS.bg,
      fontFamily: 'Geologica',
      color: COLORS.text
    }
  },
  h('div', { style: { display: 'flex', flexDirection: 'column', background: COLORS.surface, borderRadius: '14px' } }, rows.map(metricRow)),
  h(
    'div',
    { style: { display: 'flex', gap: '26px', padding: '18px 30px 4px 30px' } },
    legendDot(COLORS.first, legendName(A)),
    legendDot(COLORS.second, legendName(B))
  )
);

const WEIGHTS = [400, 500, 600];
const fontDir = join(ROOT, 'card-fonts');
if (WEIGHTS.some((weight) => !existsSync(join(fontDir, `Geologica-${weight}.ttf`)))) {
  mkdirSync(fontDir, { recursive: true });
  const source = resolve(here, '../../apps/desktop/src/renderer/src/assets/fonts/Geologica-latin.woff2');
  const cut = [
    'import sys',
    'from fontTools.ttLib import TTFont',
    'from fontTools.varLib.instancer import instantiateVariableFont',
    'for weight in sys.argv[3:]:',
    ' f = instantiateVariableFont(TTFont(sys.argv[1]), {"wght": int(weight)}); f.flavor = None',
    ' f.save(f"{sys.argv[2]}/Geologica-{weight}.ttf")'
  ].join('\n');
  const convert = spawnSync('python', ['-c', cut, source, fontDir, ...WEIGHTS.map(String)], { encoding: 'utf8' });
  if (convert.status !== 0) throw new Error(`cutting the font needs Python with fontTools:\n${convert.stderr}`);
}

const svg = await satori(card, {
  width: 940,
  fonts: WEIGHTS.map((weight) => ({
    name: 'Geologica',
    data: readFileSync(join(fontDir, `Geologica-${weight}.ttf`)),
    weight,
    style: 'normal'
  }))
});
const png = new Resvg(svg, { fitTo: { mode: 'width', value: 1880 } }).render().asPng();
const out = option('out') ?? join(ROOT, 'results', 'benchmark.png');
writeFileSync(out, png);
console.log(`wrote ${out} (${(png.length / 1024).toFixed(0)} KB)`);
