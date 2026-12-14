/*
 * Oracle: how the web view (3.0.5) reads its saved state, for the Rust port
 * (crates/nemora-app/tests/view_state_oracle.rs). Regenerate with
 * `tools/oracle/run.ps1 -Name view-state -Old E:\NemoraReborn\apps\desktop`.
 *
 * The view keeps ten slices of state (`LocalStorage`). At a start it parses the saved text, fills
 * every key the defaults have and the text lacks (`addMissingPropsToAnObject`, copied unchanged into
 * tools/oracle/view-state/ with the defaults), and writes the result back with `JSON.stringify`.
 * Each case is a text and what the view makes of it, or `null` where the view throws.
 *
 * - `number`, `string`: one value, parsed and written back. Number tokens in every JSON form
 *   (exponents, fractions with trailing zeros, -0, values that overflow or underflow, random bit
 *   patterns); strings with control characters, escapes, U+2028, astral characters.
 * - `slice`: one slice's text, as the core keeps it (`view.<slice>`), filled the way a start fills
 *   that slice.
 * - `blob`: the whole store, filled.
 *
 * Slices and blobs are the defaults mutated: keys removed at any depth, added (index-like names
 * among them, which JavaScript orders first), duplicated, reordered; leaves and objects replaced
 * by every kind of value, including the truthy primitives on which the view throws.
 */
import addMissingPropsToAnObject from './view-state/addMissingPropsToAnObject';
import { LOCAL_STORAGE_DEFAULT_TEMPLATE } from './view-state/template';

// mulberry32: only generates the inputs.
const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261215);
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];

/** A JSON text tree that keeps the exact tokens it will be written with. */
type Node =
  | { t: 'raw'; text: string }
  | { t: 'arr'; items: Node[] }
  | { t: 'obj'; entries: [string, Node][] };

const quote = (s: string) => JSON.stringify(s);

const fromValue = (value: unknown): Node => {
  if (Array.isArray(value)) return { t: 'arr', items: value.map(fromValue) };
  if (value && typeof value === 'object')
    return { t: 'obj', entries: Object.entries(value).map(([k, v]) => [quote(k), fromValue(v)]) };
  return { t: 'raw', text: JSON.stringify(value) };
};

const space = () => (prng() < 0.85 ? '' : pick([' ', '\n', '\t', '\r\n', '  ']));
const write = (node: Node): string => {
  if (node.t === 'raw') return node.text;
  if (node.t === 'arr') return `[${space()}${node.items.map((n) => `${write(n)}${space()}`).join(`,${space()}`)}]`;
  return `{${space()}${node.entries.map(([k, v]) => `${k}${space()}:${space()}${write(v)}`).join(`,${space()}`)}${space()}}`;
};

// Number tokens.
const FIXED_NUMBERS = [
  '0', '-0', '0.0', '-0.0', '0e5', '1', '1.0', '1.50', '10', '1e2', '1E2', '1e+2', '1e-2', '0.1', '0.2', '0.30000000000000004',
  '2.2199999999999998', '2.22', '0.6', '5', '25', '40', '1797196196859', '1797196196859.0', '9007199254740991',
  '9007199254740992', '9007199254740993', '123456789012345678901234567890', '1e21', '999999999999999999999',
  '1e20', '100000000000000000000', '123e18', '1e-6', '0.000001', '1e-7', '0.0000001', '1.5e-7', '5e-324', '2e-324',
  '3e-324', '1e-400', '1e308', '1.7976931348623157e308', '1.8e308', '1e400', '-1e400', '4.35', '0.1e1', '12.340e-1',
  '-12', '-0.000001', '-1e-7', '1234567.8', '0.5', '1.25e3', '6.02214076e23', '-2.5e-10', '100', '255.0'
];
const randomDouble = () => {
  const view = new DataView(new ArrayBuffer(8));
  for (;;) {
    view.setUint32(0, int(2 ** 32));
    view.setUint32(4, int(2 ** 32));
    const value = view.getFloat64(0);
    if (Number.isFinite(value)) return value;
  }
};
const randomNumberToken = (): string => {
  const kind = int(6);
  if (kind === 0) return pick(FIXED_NUMBERS);
  if (kind === 1) return String(randomDouble());
  if (kind === 2) return randomDouble().toExponential(int(20));
  if (kind === 3) return String((int(2) ? -1 : 1) * int(100000) / 10 ** int(8));
  if (kind === 4) return (prng() * 10 ** (int(40) - 20)).toPrecision(1 + int(21));
  return String(int(2 ** 31) * 2 ** int(40));
};

// String tokens.
const CHARS = [
  ...Array.from({ length: 32 }, (_, i) => String.fromCharCode(i)), '"', '\\', '/', '\u007f', '\u2028', '\u2029',
  'a', 'Z', ' ', 'é', 'Ж', 'ё', '残', '酷', '\u00a0', '\ufeff', '\ud83d\ude00', '\ud834\udd1e', '$', '%', '<', '>'
];
const randomStringToken = (): string => {
  let out = '"';
  for (let i = int(12); i > 0; i -= 1) {
    const ch = pick(CHARS);
    const form = int(4);
    if (form === 0) {
      // Every UTF-16 unit escaped, astral characters as a pair.
      out += Array.from({ length: ch.length }, (_, k) => {
        const hex = ch.charCodeAt(k).toString(16).padStart(4, '0');
        return `\\u${int(2) ? hex : hex.toUpperCase()}`;
      }).join('');
    } else if (ch === '/' && form === 1) out += '\\/';
    else out += JSON.stringify(ch).slice(1, -1);
  }
  return `${out}"`;
};

const EXTRA_KEYS = ['extra', 'isNew', '0', '1', '2', '10', '01', '-1', '4294967294', '4294967295', 'Ж', '残', 'a b', '__proto__', 'constructor', 'toString', 'length', ''];
const randomLeaf = (): Node => {
  const kind = int(7);
  if (kind === 0) return { t: 'raw', text: randomNumberToken() };
  if (kind === 1) return { t: 'raw', text: randomStringToken() };
  if (kind === 2) return { t: 'raw', text: pick(['true', 'false', 'null']) };
  if (kind === 3) return { t: 'arr', items: Array.from({ length: int(4) }, randomLeaf) };
  if (kind === 4) return { t: 'obj', entries: Array.from({ length: int(3) }, () => [quote(pick(EXTRA_KEYS)), randomLeaf()]) };
  return { t: 'raw', text: quote(pick(['aToZ', 'Home', 'repeat-1', 'normal', 'songs', 'gcayngw7bn45gb5pgu645fa2yu'])) };
};
/** What can take an object's place: the falsy values the view treats as missing, and those it throws on. */
const objectReplacement = (): Node => {
  const kind = int(9);
  if (kind <= 4) return { t: 'raw', text: pick(['null', 'false', '0', '""', '-0', '0.0']) };
  if (kind === 5) return { t: 'arr', items: Array.from({ length: int(4) }, randomLeaf) };
  if (kind === 6) return { t: 'obj', entries: [] };
  return { t: 'raw', text: pick(['true', '1', '"x"', '"preferences"', '2.5']) };
};

const clone = (node: Node): Node => JSON.parse(JSON.stringify(node)) as Node;
const objects = (node: Node, out: Node[] = []): Node[] => {
  if (node.t === 'obj') {
    out.push(node);
    for (const [, v] of node.entries) objects(v, out);
  } else if (node.t === 'arr') for (const v of node.items) objects(v, out);
  return out;
};

const mutate = (root: Node, steps: number): Node => {
  for (let i = 0; i < steps; i += 1) {
    const all = objects(root);
    if (all.length === 0) break;
    const target = pick(all) as Extract<Node, { t: 'obj' }>;
    const op = int(7);
    const at = int(target.entries.length + 1);
    if (op === 0 && target.entries.length > 0) target.entries.splice(int(target.entries.length), 1);
    else if (op === 1) target.entries.splice(at, 0, [quote(pick(EXTRA_KEYS)), randomLeaf()]);
    else if (op === 2 && target.entries.length > 0) {
      const [k] = pick(target.entries);
      target.entries.splice(at, 0, [k, randomLeaf()]);
    } else if (op === 3) target.entries.sort(() => prng() - 0.5);
    else if (op === 4 && target.entries.length > 0) {
      const entry = pick(target.entries);
      entry[1] = entry[1].t === 'obj' ? objectReplacement() : randomLeaf();
    } else if (op === 5 && target.entries.length > 0) {
      const entry = pick(target.entries);
      entry[1] = randomLeaf();
    } else if (target.entries.length > 0) {
      const entry = pick(target.entries);
      if (entry[1].t === 'obj') entry[1] = objectReplacement();
    }
  }
  return root;
};

type Case = { kind: string; slice?: string; input: string; output: string | null };
const cases: Case[] = [];
const run = (f: () => unknown): string | null => {
  try {
    return JSON.stringify(f());
  } catch {
    return null;
  }
};

for (let i = 0; i < 600; i += 1) {
  const input = randomNumberToken();
  cases.push({ kind: 'number', input, output: run(() => JSON.parse(input)) });
}
for (const input of FIXED_NUMBERS) cases.push({ kind: 'number', input, output: run(() => JSON.parse(input)) });
for (let i = 0; i < 300; i += 1) {
  const input = randomStringToken();
  cases.push({ kind: 'string', input, output: run(() => JSON.parse(input)) });
}

const template = LOCAL_STORAGE_DEFAULT_TEMPLATE as unknown as Record<string, unknown>;
const slices = Object.keys(template);
for (const slice of slices) {
  const fill = (text: string) =>
    run(() => (addMissingPropsToAnObject(template, { [slice]: JSON.parse(text) } as never) as Record<string, unknown>)[slice]);
  const base = fromValue(template[slice]);
  cases.push({ kind: 'slice', slice, input: write(base), output: fill(write(base)) });
  for (let i = 0; i < 60; i += 1) {
    const node = i < 8 ? (i < 4 ? objectReplacement() : randomLeaf()) : mutate(clone(base), 1 + int(5));
    const input = write(node);
    cases.push({ kind: 'slice', slice, input, output: fill(input) });
  }
}

const blob = fromValue(template);
for (let i = 0; i < 300; i += 1) {
  const node = i === 0 ? clone(blob) : i < 12 ? objectReplacement() : mutate(clone(blob), 1 + int(12));
  const input = write(node);
  cases.push({ kind: 'blob', input, output: run(() => addMissingPropsToAnObject(template, JSON.parse(input))) });
}

process.stdout.write(JSON.stringify({ template: JSON.stringify(template), cases }, null, 1));
