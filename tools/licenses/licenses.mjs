#!/usr/bin/env node
/**
 * Writes apps/desktop/open_source_licenses.txt, the list Settings > About shows, from what the
 * Windows build actually ships:
 *
 *   - manual.txt: Nemora's own licence and the assets no package manager knows of (icons, fonts,
 *     illustrations);
 *   - the C++ vendored into the audio engine (crates/nemora-audio/vendor);
 *   - every Rust crate the Windows app depends on: normal dependencies, not build or dev ones
 *     (procedural macros count as normal ones and are credited too, though they only run while
 *     building);
 *   - every npm package bundled into the view: the lockfile's non-dev packages;
 *   - what a crate carries of other projects below its own root (libwebp in libwebp-sys);
 *   - for the native build, what is in the program without being a package of it (`others`): Rust's
 *     standard library, code copied into the fork of GPUI, NSIS and Tauri's template in the
 *     installer. Their texts are in texts/ where no package on the machine has them.
 *
 *   node tools/licenses/licenses.mjs           # rewrite the file
 *   node tools/licenses/licenses.mjs --check   # fail if it is out of date (CI)
 *
 * With --native it writes apps/desktop-native/open_source_licenses.txt instead, for the native build
 * (docs/gpui/06-platform-release.md, section 3): the crates of its own Cargo workspace, the fork of
 * GPUI in third_party/ among them, and those of the MCP server beside it. It ships no web view, so of
 * the npm packages only those are listed whose code or data was rewritten in Rust (PORTED).
 *
 * Short licences (MIT, BSD, ISC, Zlib...) carry each project's own copyright line, so their text is
 * printed per project, with projects sharing an identical text grouped. Long ones (Apache-2.0,
 * MPL-2.0...) are the same document everywhere: printed once at the end, after the list of what is
 * under them; a project's own NOTICE file, which Apache-2.0 requires to travel with it, is printed
 * with the project. For a choice of licences ("MIT OR Apache-2.0") the first of PREFERRED is taken.
 */
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const NATIVE = process.argv.includes('--native');
const OUT = join(ROOT, NATIVE ? 'apps/desktop-native/open_source_licenses.txt' : 'apps/desktop/open_source_licenses.txt');
const MANUAL = join(dirname(fileURLToPath(import.meta.url)), 'manual.txt');
const SEPARATOR = '* * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * * *';

/** Licences in the order one is chosen from an "OR"; anything else is taken as written. */
const PREFERRED = ['MIT', 'MIT-0', 'ISC', '0BSD', 'BSD-2-Clause', 'BSD-3-Clause', 'Zlib', 'Unlicense', 'CC0-1.0', 'Apache-2.0', 'BSL-1.0', 'Unicode-3.0', 'CDLA-Permissive-2.0', 'MPL-2.0'];
/** The same document for every project: printed once. */
const LONG = new Set(['Apache-2.0', 'MPL-2.0', 'BSL-1.0', 'Unicode-3.0', 'CC0-1.0', 'CDLA-Permissive-2.0']);

/** What a licence file's text is, from words only that licence uses. */
const KINDS = [
  ['Apache-2.0', /Apache License,?\s+Version 2\.0/i],
  ['MPL-2.0', /Mozilla Public License,?\s+(Version|v\.?)\s*2\.0/i],
  ['BSL-1.0', /Boost Software License/i],
  ['Unicode-3.0', /UNICODE LICENSE V3/i],
  ['Unicode-DFS-2016', /UNICODE, INC\. LICENSE AGREEMENT/i],
  ['CDLA-Permissive-2.0', /Community Data License Agreement/i],
  ['CC0-1.0', /CC0 1\.0 Universal|Creative Commons Zero/i],
  ['Unlicense', /This is free and unencumbered software released into the public domain/i],
  // MIT without its one condition, the notice.
  ['MIT-0', /Permission is hereby granted, free of charge/i, (t) => !/subject to the following conditions/i.test(t)],
  ['MIT', /Permission is hereby granted, free of charge/i],
  ['0BSD', /Permission to use, copy, modify, and\/or distribute this software for any purpose with or without fee is hereby granted\.\s*THE SOFTWARE IS PROVIDED/i],
  ['ISC', /Permission to use, copy, modify, and\/or distribute this software for any/i],
  ['BSD-3-Clause', /Neither the name/i, (t) => /Redistribution and use in source and binary forms/i.test(t)],
  ['BSD-2-Clause', /Redistribution and use in source and binary forms/i],
  ['Zlib', /This software is provided ['‘]as-is['’]/i]
];
/** Licences whose words another one has too: beside the first, the second is not one of its own. */
const WITHIN = [
  ['BSD-3-Clause', 'BSD-2-Clause'],
  ['MIT-0', 'MIT'],
  ['0BSD', 'ISC'],
  ...['BSL-1.0', 'Unicode-3.0', 'Unicode-DFS-2016'].flatMap((id) => [[id, 'MIT'], [id, 'MIT-0']])
];
/** Every licence a file holds the words of: some files hold several (aws-lc, libm). */
const kindsOf = (text) => {
  const flat = text.replace(/\s+/g, ' ');
  const kinds = KINDS.filter(([, pattern, extra]) => pattern.test(flat) && (!extra || extra(flat))).map(([id]) => id);
  return kinds.filter((id) => !WITHIN.some(([whole, part]) => id === part && kinds.includes(whole)));
};

const LICENCE_FILE = /^(licen[cs]e|copying|unlicense|notice|copyright|patents)/i;
const read = (file) => readFileSync(file, 'utf8').replace(/^﻿/, '').replace(/\r\n?/g, '\n');
const files = (dir) =>
  existsSync(dir)
    ? readdirSync(dir)
        // An .spdx file describes the licence for machines; it is not its text. Nor is a source file.
        .filter((name) => LICENCE_FILE.test(name) && !/\.(spdx|svg|rs|c|h)$/i.test(name) && statSync(join(dir, name)).isFile())
        .sort()
        .map((name) => ({ name, text: read(join(dir, name)).trim() }))
    : [];

/** Folders of a crate that are not built into Nemora; `sqlcipher` is a feature it leaves off. */
const UNUSED = /^(target|\.git|tests?|examples|benches|html5lib-tests|xml5lib-tests|sqlcipher)$/;
/** The folders below a crate's root with a licence of their own: another project's code in it. */
function carried(project) {
  const found = [];
  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (!entry.isDirectory() || UNUSED.test(entry.name)) continue;
      const inside = join(dir, entry.name);
      if (files(inside).some((f) => kindsOf(f.text).length)) {
        const path = relative(project.dir, inside).replace(/\\/g, '/');
        found.push({ ...project, name: `${project.name}/${path}`, licence: null, dir: inside });
      }
      walk(inside);
    }
  };
  walk(project.dir);
  return found;
}

/**
 * The licences one complies with, from an SPDX-ish expression ("A OR B", "A/B", "(A OR B) AND C"):
 * of a choice, the preferred one whose text the project ships, else the preferred one.
 */
function chosen(expression, shipped) {
  return expression
    .replace(/[()]/g, ' ')
    .split(/\s+AND\s+/i)
    .map((part) =>
      part
        .split(/\s+OR\s+|\s*\/\s*/i)
        .map((id) => id.trim())
        .filter(Boolean)
    )
    .map(
      (options) =>
        PREFERRED.find((id) => options.includes(id) && shipped.has(id)) ??
        PREFERRED.find((id) => options.includes(id)) ??
        options[0]
    );
}

// --- what ships -----------------------------------------------------------------------------------

/** The crates the given roots of the Cargo workspace in `cwd` depend on when built for Windows. */
function rustCrates(cwd, rootNames) {
  const metadata = JSON.parse(
    execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc'], {
      cwd,
      maxBuffer: 256 * 1024 * 1024,
      encoding: 'utf8'
    })
  );
  const byId = new Map(metadata.packages.map((p) => [p.id, p]));
  const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]));
  const roots = rootNames.map((name) => metadata.packages.find((p) => p.name === name));
  const seen = new Set();
  const stack = roots.filter(Boolean).map((p) => p.id);
  while (stack.length) {
    const id = stack.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const dep of nodes.get(id).deps) {
      // `cargo metadata` merges a crate's features across all builds, so the `specta` feature only
      // the desktop's tests enable (PLAN/21 P21.2) looks like a normal dependency of the core
      // here; `cargo tree -e normal` shows it is not in the app.
      if (byId.get(dep.pkg).name === 'specta') continue;
      if (dep.dep_kinds.some((k) => k.kind === null)) stack.push(dep.pkg);
    }
  }
  // The workspace's own crates are Nemora; the fork of GPUI in third_party/ is Zed's, with our changes.
  const isOthers = (p) => p.source || p.manifest_path.replace(/\\/g, '/').includes('/third_party/');
  return [...seen]
    .map((id) => byId.get(id))
    .filter(isOthers)
    .map((p) => ({
      name: p.name,
      version: p.version,
      licence: p.license ?? null,
      home: p.repository ?? p.homepage ?? `https://crates.io/crates/${p.name}`,
      authors: p.authors ?? [],
      dir: dirname(p.manifest_path),
      // Apache-2.0 asks a changed work to say that it was changed.
      changed: p.source ? null : 'https://github.com/Nikenmar/Nemora/blob/main/third_party/gpui/NEMORA.md'
    }));
}

function npmPackages() {
  const desktop = join(ROOT, 'apps/desktop');
  const lock = JSON.parse(read(join(desktop, 'package-lock.json')));
  return Object.entries(lock.packages)
    .filter(([path, entry]) => path && !entry.dev && !entry.link)
    .map(([path, entry]) => {
      const dir = join(desktop, path);
      const manifest = existsSync(join(dir, 'package.json')) ? JSON.parse(read(join(dir, 'package.json'))) : {};
      const name = path.split('node_modules/').at(-1);
      const repository = typeof manifest.repository === 'string' ? manifest.repository : manifest.repository?.url;
      return {
        name,
        version: entry.version,
        licence: entry.license ?? manifest.license ?? null,
        home: (repository ?? manifest.homepage ?? `https://www.npmjs.com/package/${name}`).replace(/^git\+/, '')
          .replace(/\.git$/, '')
          .replace(/^git@github\.com[:/]|^(?=[\w-]+\/[\w.-]+$)/, 'https://github.com/'),
        authors: [typeof manifest.author === 'string' ? manifest.author : manifest.author?.name].filter(Boolean),
        dir,
        optional: Boolean(entry.optional)
      };
    })
    // Optional platform builds (a binary for macOS or Linux) are never bundled.
    .filter((p) => !p.optional || existsSync(p.dir));
}

/**
 * The npm packages whose code or data the crates have in Rust: Japanese, Korean and Chinese in Latin
 * letters (crates/nemora-app/src/lyrics), `t()` and `<Trans>` (crates/nemora-i18n), the closest name
 * of an artist (crates/nemora-app/src/net/similarity.rs).
 */
const PORTED = [
  '@neos21/detect-chinese',
  '@sglkc/kuromoji',
  '@sglkc/kuroshiro',
  '@sglkc/kuroshiro-analyzer-kuromoji',
  'didyoumean2',
  'html-parse-stringify',
  'i18next',
  'pinyin-pro',
  'react-i18next',
  'romaja',
  'wanakana'
];
function portedPackages() {
  const packages = npmPackages().filter((p) => PORTED.includes(p.name) && existsSync(p.dir));
  const missing = PORTED.filter((name) => !packages.some((p) => p.name === name));
  if (missing.length) throw new Error(`not in apps/desktop/node_modules: ${missing.join(', ')}; run npm ci there`);
  return packages.map((p) => ({ ...p, version: `${p.version}, in part, in Rust` }));
}

/** What the native build has of projects that are no package of it. */
function others() {
  const text = (name) => join(ROOT, 'tools/licenses/texts', name);
  const one = (name, what, home, dir, licence = null) => ({ name, version: what, home, dir, licence, authors: [] });
  const shaders = 'the shaders of gpui_renderer_d3d11';
  return [
    one('rust', 'standard library', 'https://github.com/rust-lang/rust', text('rust')),
    one('slug', `coverage of curves, in ${shaders}`, 'https://github.com/EricLengyel/Slug', text('slug')),
    one('windows-terminal', `contrast and gamma of text, in gpui and ${shaders}`, 'https://github.com/microsoft/terminal', text('terminal')),
    one('skia', `correction of grayscale text, in ${shaders}`, 'https://github.com/google/skia', text('skia')),
    one('nsis', '3.13, the installer', 'https://nsis.sourceforge.io', text('nsis')),
    one('tauri', 'template and plugin of the installer', 'https://github.com/tauri-apps/tauri', join(ROOT, 'apps/desktop/node_modules/@tauri-apps/api'), 'MIT OR Apache-2.0'),
    one('cldr', 'names of months and days, patterns of dates, numbers and lists', 'https://cldr.unicode.org', join(ROOT, 'tools/licenses/texts/cldr'), 'Unicode-3.0')
  ];
}

/** The C++ copied into the audio engine; vendor/signalsmith/README.md says where each part is from. */
function vendored() {
  const root = join(ROOT, 'crates/nemora-audio/vendor/signalsmith');
  const from = {
    'signalsmith-stretch': 'https://github.com/Signalsmith-Audio/signalsmith-stretch',
    'signalsmith-linear': 'https://github.com/Signalsmith-Audio/linear',
    wrapper: 'https://github.com/colinmarc/signalsmith-stretch-rs'
  };
  return Object.entries(from).map(([name, home]) => ({
    name: `signalsmith/${name}`,
    version: 'vendored',
    licence: null,
    home,
    authors: [],
    dir: join(root, name)
  }));
}

// --- grouping -------------------------------------------------------------------------------------

const normalise = (text) => text.replace(/\s+/g, ' ').trim();
const long = new Map(); // licence id -> { text, projects }
const short = new Map(); // normalised text -> { text, projects }
const unknown = [];

function credit(project) {
  const found = files(project.dir);
  const classified = found.map((f) => ({ ...f, kinds: kindsOf(f.text) }));
  const shipped = new Set(classified.flatMap((f) => f.kinds));
  const ids = project.licence ? chosen(project.licence, shipped) : [...shipped];
  if (!ids.length) {
    unknown.push(project);
    return;
  }
  const label = `${project.name} ${project.version} (${project.home})${project.changed ? `, changed for Nemora: ${project.changed}` : ''}`;
  const print = (text) => {
    const key = normalise(text);
    const entry = short.get(key) ?? { text, projects: [] };
    if (!entry.projects.includes(label)) entry.projects.push(label);
    short.set(key, entry);
  };
  // A text under a licence the project does not name is of something it carries (Lucide's icons in
  // gpui-kit-assets), and a patent grant goes with the licence beside it.
  for (const f of classified) {
    const isForeign = project.licence && f.kinds.length && !f.kinds.some((id) => project.licence.includes(id));
    if (isForeign || /^patents/i.test(f.name)) print(f.text);
  }
  for (const id of ids) {
    if (LONG.has(id)) {
      const entry = long.get(id) ?? { text: null, projects: [] };
      // A file that only names the licence is not its text.
      entry.text ??= classified.find((f) => f.kinds.length === 1 && f.kinds[0] === id && f.text.length > 1000)?.text ?? null;
      const notice = classified.find((f) => /^notice/i.test(f.name));
      entry.projects.push(notice ? `${label}\n\n${notice.text}` : label);
      long.set(id, entry);
      continue;
    }
    // The project's own text for this licence, alone or with others in one file, or the only licence
    // file it has.
    const own =
      classified.find((f) => f.kinds.length === 1 && f.kinds[0] === id) ??
      classified.find((f) => f.kinds.includes(id)) ??
      (classified.length === 1 && !classified[0].kinds.length ? classified[0] : null);
    const text = own?.text ?? standardText(id, project);
    if (!text) {
      unknown.push(project);
      continue;
    }
    print(text);
  }
}

/** For a project that names a short licence but ships no file of it: the standard wording. */
const STANDARD = {};
function standardText(id, project) {
  const template = STANDARD[id];
  if (!template) return null;
  // An SPDX description, when there is one, names the holder.
  const spdx = existsSync(project.dir) ? readdirSync(project.dir).find((name) => /\.spdx$/i.test(name)) : null;
  const declared = spdx && read(join(project.dir, spdx)).match(/^PackageCopyrightText:\s*(.+)$/m)?.[1].trim();
  const holders =
    declared || project.authors.map((a) => a.split('<')[0].trim()).join(', ') || `the ${project.name} authors`;
  return template.replace(/^Copyright.*$/m, `Copyright (c) ${holders}`);
}

// --- output ---------------------------------------------------------------------------------------

/** Code-unit order: the same on every machine, unlike a locale's. */
const byText = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const heading = (title) =>`${title}\n${'='.repeat(title.length)}`;
const block = (title, body) => `${heading(title)}\n\n${body.trim()}\n\n${SEPARATOR}\n`;
const shortName = (projects) => {
  const names = [...new Set(projects.map((p) => p.split(' ')[0]))];
  return (names.length > 3 ? `${names.slice(0, 3).join(', ')} and ${names.length - 3} more` : names.join(', ')).toUpperCase();
};

// What the installer ships: the app and the MCP server beside it (PLAN/22).
const crates = NATIVE
  ? [...rustCrates(join(ROOT, 'apps/desktop-native'), ['nemora-desktop-native']), ...rustCrates(ROOT, ['nemora-mcp'])]
  : rustCrates(ROOT, ['nemora-desktop', 'nemora-mcp']);
const packages = NATIVE ? portedPackages() : npmPackages();
const byNameVersion = new Map(crates.map((c) => [`${c.name} ${c.version}`, c]));
const inside = [...byNameVersion.values()].filter((c) => !c.changed).flatMap(carried);
const all = [...vendored(), ...(NATIVE ? others() : []), ...byNameVersion.values(), ...inside, ...packages].sort((a, b) => byText(a.name, b.name) || byText(a.version, b.version));

// A standard text for each short licence, from a project that ships one, with its copyright
// line to be replaced.
for (const project of all) {
  for (const f of files(project.dir)) {
    const [kind, ...more] = kindsOf(f.text);
    if (kind && !more.length && !LONG.has(kind) && !STANDARD[kind] && /^Copyright/m.test(f.text)) STANDARD[kind] = f.text;
  }
}
for (const project of all) credit(project);

if (unknown.length) {
  console.error(`no licence found for:\n${unknown.map((p) => `  ${p.name} ${p.version} (${p.dir})`).join('\n')}`);
  process.exit(1);
}
const missingText = [...long].filter(([, entry]) => !entry.text).map(([id]) => id);
if (missingText.length) {
  console.error(`no project ships the text of ${missingText.join(', ')}`);
  process.exit(1);
}

const parts = [read(MANUAL).trimEnd(), ''];
parts.push(
  block(
    'SQLITE',
    'SQLite is compiled into Nemora (through the libsqlite3-sys crate, credited below). It is in the public domain: https://sqlite.org/copyright.html'
  )
);
if (NATIVE) {
  // The cursors of the middle button's autoscroll, in the fork of GPUI's Windows platform, and the
  // motion of scrolling (third_party/gpui/src/elements: wheel_motion.rs, autoscroll.rs).
  const cursors = 'third_party/gpui-platform-windows/resources/cursors/LICENSE';
  const motion = "The motion of the wheel's scroll and of the autoscroll follows Chromium's code, in Rust.\n\n";
  parts.push(block('CHROMIUM', motion + read(join(ROOT, cursors))));
}
for (const entry of [...short.values()].sort((a, b) => byText(a.projects[0], b.projects[0]))) {
  parts.push(block(shortName(entry.projects), `${entry.projects.join('\n')}\n\n${entry.text}`));
}
for (const [id, entry] of [...long].sort(([a], [b]) => byText(a, b))) {
  const source =
    id === 'MPL-2.0'
      ? 'The source code of these projects is available at the addresses given.\n\n'
      : '';
  parts.push(block(`UNDER ${id}`, `${entry.projects.join('\n\n')}\n\n${source}${entry.text}`));
}
const text = `${parts.join('\n')}\n`;

if (process.argv.includes('--check')) {
  const current = existsSync(OUT) ? read(OUT) : '';
  if (current !== text) {
    console.error(`${OUT} is out of date: run node tools/licenses/licenses.mjs${NATIVE ? ' --native' : ''}`);
    process.exit(1);
  }
  console.log('licences up to date');
} else {
  writeFileSync(OUT, text);
  console.log(
    `wrote ${OUT}: ${byNameVersion.size} crates, ${packages.length} npm packages, ${inside.length} carried, ${short.size} short texts, ${long.size} long (${(text.length / 1024).toFixed(0)} KB)`
  );
}
