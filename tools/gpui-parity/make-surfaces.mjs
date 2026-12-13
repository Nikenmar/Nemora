// Writes tools/gpui-parity/surfaces.toml, the surface manifest of the GPUI parity stand
// (docs/gpui/03-parity.md, sections 6 and 7), from the shots of tools/redesign/shots.mjs.
//
//   node tools/gpui-parity/make-surfaces.mjs [--check]
//
// Each shot's `setup` (JavaScript run in the web view) is translated into the steps of the shared
// vocabulary both drivers run. A setup it cannot translate keeps its JavaScript in `cdp` and is
// marked `neutral = false`: the web driver can still shoot it, the native driver cannot until the
// step is added to the vocabulary. With --check it only reports whether the file is up to date.
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const here = import.meta.dirname;
const source = readFileSync(resolve(here, '../redesign/shots.mjs'), 'utf8');
const target = resolve(here, 'surfaces.toml');

/** The text of `const <name> = [ ... ];` evaluated as data (setups are plain template strings). */
function shotArray(name) {
  const start = source.indexOf(`const ${name} = [`);
  if (start < 0) throw new Error(`no ${name} in shots.mjs`);
  const open = source.indexOf('[', start);
  const close = source.indexOf('\n];', open);
  return new Function(`return ${source.slice(open, close + 2)}`)();
}

/** `D.artist.artistId` -> `@artist.artistId`; strings stay as they are. */
const value = (expr) => {
  const trimmed = expr.trim();
  const quoted = /^'(.*)'$/.exec(trimmed);
  if (quoted) return quoted[1];
  const data = /^D\.([\w.]+)$/.exec(trimmed);
  if (data) return `@${data[1]}`;
  if (/^(-?\d+(\.\d+)?|true|false)$/.test(trimmed)) return trimmed;
  return null;
};

/** `{ a: X, b: Y }` -> `a=X b=Y`, or null when a value is not plain data. */
function pairs(objectText) {
  const body = objectText.trim().replace(/^\{|\}$/g, '').trim();
  if (!body) return '';
  const out = [];
  for (const part of body.split(/,(?![^{]*\})/)) {
    const m = /^\s*(\w+)\s*:\s*(.+?)\s*$/.exec(part);
    if (!m) return null;
    const v = value(m[2]);
    if (v === null) return null;
    out.push(`${m[1]}=${v}`);
  }
  return out.join(' ');
}

const RULES = [
  [/^S\.go\('(\w+)'\)$/, (m) => `go ${m[1]}`],
  [
    /^S\.go\('(\w+)',\s*(\{.*\})\)$/s,
    (m) => {
      const p = pairs(m[2]);
      return p === null ? null : `go ${m[1]}${p ? ` ${p}` : ''}`;
    }
  ],
  [/^S\.prompt\('(\w+)'\)$/, (m) => `prompt ${m[1]}`],
  [/^S\.closePrompt\(\)$/, () => 'close-prompt'],
  [/^S\.updatePlayerType\('(\w+)'\)$/, (m) => `player ${m[1]}`],
  [/^S\.update\('(\w+)'\)$/, (m) => `update ${m[1]}`],
  [/^S\.togglePlay\(\)$/, () => 'key Space'],
  [/^S\.toggleMutedState\((true|false)\)$/, (m) => `set player.muted ${m[1]}`],
  [/^S\.setPreference\('([\w.]+)',\s*(.+)\)$/s, (m) => (value(m[2]) === null ? null : `set preferences.${m[1]} ${value(m[2])}`)],
  [/^await wait\((\d+)\)$/, (m) => `wait ${m[1]}`],
  [
    /^await contextMenuOn\(\['\[data-shot="([\w-]+)"\]',\s*'\[data-index="(\d+)"\]'\]\)$/,
    (m) => `context-menu ${m[1]} ${m[2]}`
  ],
  [/^await contextMenuOn\(\['\[data-shot="([\w-]+)"\]'\]\)$/, (m) => `context-menu ${m[1]}`]
];

/** Splits a setup on top-level `;` and translates each statement, or returns null. */
function translate(setup) {
  const statements = [];
  let depth = 0;
  let quote = null;
  let current = '';
  for (const ch of setup) {
    if (quote) {
      if (ch === quote) quote = null;
    } else if (ch === "'" || ch === '"' || ch === '`') quote = ch;
    else if ('([{'.includes(ch)) depth += 1;
    else if (')]}'.includes(ch)) depth -= 1;
    if (ch === ';' && depth === 0 && !quote) {
      statements.push(current.trim());
      current = '';
    } else current += ch;
  }
  if (current.trim()) statements.push(current.trim());
  const steps = [];
  for (const statement of statements) {
    const rule = RULES.find(([re]) => re.test(statement));
    if (!rule) return null;
    const step = rule[1](rule[0].exec(statement));
    if (step === null) return null;
    steps.push(step);
  }
  return steps;
}

const toml = (s) => `"${s.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/\n/g, '\\n')}"`;

function entry(shot, run) {
  const steps = translate(shot.setup);
  const lines = ['[[surface]]', `id = ${toml(shot.id)}`, `name = ${toml(shot.surface)}`, `run = ${toml(run)}`];
  if (shot.themes) lines.push(`themes = [${shot.themes.map(toml).join(', ')}]`);
  if (shot.view) lines.push(`window = [${shot.view.width}, ${shot.view.height}]`);
  if (shot.settle) lines.push(`settle_ms = ${shot.settle}`);
  if (steps) {
    lines.push('neutral = true', `steps = [${steps.map(toml).join(', ')}]`);
  } else {
    lines.push('neutral = false', `cdp = ${toml(shot.setup.trim())}`);
  }
  return lines.join('\n');
}

const shots = shotArray('SHOTS');
const empty = shotArray('EMPTY_SHOTS');
const all = [
  { id: '07-loading', surface: 'Loading (first frame)', setup: '', themes: ['dark'], run: 'library', first: true },
  ...shots.map((s) => ({ ...s, run: 'library' })),
  ...empty.map((s) => ({ ...s, run: 'empty' }))
];
const neutral = all.filter((s) => !s.first && translate(s.setup)).length;

const header = `# The surface manifest of the GPUI parity stand (docs/gpui/03-parity.md, sections 6 and 7).
# Generated by tools/gpui-parity/make-surfaces.mjs from tools/redesign/shots.mjs; regenerate, do not edit.
#
# run: the profile a surface is shot on (library: the copy of the reference profile; empty: none).
# steps: the shared vocabulary both drivers run (web over CDP, native over the bench pipe):
#   go <page> [key=value ...]   prompt <name>   close-prompt   player <normal|mini|full>
#   context-menu <data-shot> [index]   update <state>   set <key> <value>   key <chord>   wait <ms>
#   @name.field is read from the profile, as D.name.field in shots.mjs.
# neutral = false: the setup is not in the vocabulary yet; cdp holds the web driver's JavaScript.
# Every surface is shot in the dark and light themes unless themes says otherwise, at 1600x900
# unless window says otherwise, after settle_ms (default 1200).
#
# ${all.length} surfaces: ${neutral} in the shared vocabulary, ${all.length - neutral - 1} still web-only, 1 first frame.
# The matrix's further sets (primitive states, every context menu and dialog, widths, scales,
# languages, accents, motion frames) are added here as the port reaches them (section 7).
`;

const text = `${header}\n${all
  .map((s) => (s.first ? `[[surface]]\nid = "07-loading"\nname = "Loading (first frame)"\nrun = "library"\nthemes = ["dark"]\nfirst_frame = true\nneutral = true\nsteps = []` : entry(s, s.run)))
  .join('\n\n')}\n`;

if (process.argv.includes('--check')) {
  let current = '';
  try {
    current = readFileSync(target, 'utf8');
  } catch {}
  if (current !== text) {
    console.error('surfaces.toml is out of date: run node tools/gpui-parity/make-surfaces.mjs');
    process.exitCode = 1;
  } else console.log('surfaces.toml is up to date');
} else {
  writeFileSync(target, text);
  console.log(`surfaces.toml: ${all.length} surfaces, ${neutral} in the shared vocabulary, ${all.length - neutral - 1} web-only`);
}
