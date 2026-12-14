/*
 * Oracle: runs the web view's colour code (3.0.5, copied unchanged into tools/oracle/color/) on
 * generated covers, accents and palettes and prints the inputs with the answers, for the Rust port
 * (crates/nemora-core/tests/color_oracle.rs). Regenerate with `tools/oracle/run.ps1 -Name color`.
 *
 * Covers are 32 x 32 RGBA, the copy `readCoverTone` reads, made from flat colours, blobs, specks,
 * gradients, noise and transparent areas so every branch of `coverToneOf` is taken: grey covers,
 * one hue, two hues apart and close, pastel mixes that average to grey, yellows that deepen to
 * amber, specks of colour on grey near the thresholds, colours outside the screen's gamut,
 * half-transparent pixels and an all-transparent cover.
 */
import { ACCENT_PRESETS, accentTokens, coverAccentTokens } from './color/accentPalette';
import { coverGlow } from './color/coverLight';
import { coverToneOf } from './color/coverTone';
import { FRAME_SHADES } from './color/framePalette';

// mulberry32: only generates the inputs.
const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261214);
const int = (n: number) => Math.floor(prng() * n);

const SIDE = 32;
type Rgba = [number, number, number, number];

/** An sRGB colour from a hue (degrees), a saturation and a lightness, all HSL. */
const hsl = (h: number, s: number, l: number, a = 255): Rgba => {
  const k = (n: number) => (n + h / 30) % 12;
  const q = s * Math.min(l, 1 - l);
  const f = (n: number) => l - q * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return [Math.round(f(0) * 255), Math.round(f(8) * 255), Math.round(f(4) * 255), a];
};

const cover = (paint: (x: number, y: number) => Rgba): Uint8ClampedArray => {
  const pixels = new Uint8ClampedArray(SIDE * SIDE * 4);
  for (let y = 0; y < SIDE; y++) {
    for (let x = 0; x < SIDE; x++) pixels.set(paint(x, y), (y * SIDE + x) * 4);
  }
  return pixels;
};

const mix = (a: Rgba, b: Rgba, t: number): Rgba => a.map((v, i) => Math.round(v + (b[i] - v) * t)) as Rgba;
const noisy = (c: Rgba, amount: number): Rgba =>
  [...c.slice(0, 3).map((v) => Math.max(0, Math.min(255, v + Math.round((prng() - 0.5) * amount)))), c[3]] as Rgba;
const randomColour = (): Rgba => hsl(prng() * 360, prng(), 0.1 + prng() * 0.8);

const covers: { kind: string; pixels: Uint8ClampedArray }[] = [];
const add = (kind: string, pixels: Uint8ClampedArray) => covers.push({ kind, pixels });

// Greys, black and white.
for (const l of [0, 0.05, 0.2, 0.45, 0.7, 0.95, 1]) add('grey', cover(() => hsl(0, 0, l)));
// One hue, every bin of the wheel, at a few depths.
for (let h = 0; h < 360; h += 10) add('flat', cover(() => noisy(hsl(h + 3, 0.4 + prng() * 0.6, 0.25 + prng() * 0.5), 12)));
// Yellows, where the tone deepens to amber.
for (let h = 76; h <= 118; h += 6) add('yellow', cover(() => noisy(hsl(h, 0.9, 0.5), 8)));
// Colours at the edge of the screen's gamut.
for (const c of [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 0, 255], [0, 255, 255], [255, 255, 0]] as const)
  add('gamut', cover(() => [c[0], c[1], c[2], 255]));
// Two colours, far apart and close on the wheel, in different shares.
for (let n = 0; n < 30; n++) {
  const h = prng() * 360;
  const apart = n % 2 === 0 ? 120 + prng() * 120 : 20 + prng() * 25;
  const a = hsl(h, 0.8, 0.45);
  const b = hsl(h + apart, 0.8, 0.5);
  const split = 6 + int(20);
  add('two', cover((x) => noisy(x < split ? a : b, 10)));
}
// Pastel: sky blue, pink and white, averaging to nearly grey.
for (let n = 0; n < 10; n++) {
  const sky = hsl(205, 0.7, 0.8);
  const pink = hsl(340, 0.7, 0.85);
  const white = hsl(0, 0, 0.97);
  add('pastel', cover((x, y) => noisy([sky, pink, white][(x + y * (n + 1)) % 3], 6)));
}
// Specks of colour on grey, around the colourful-share thresholds (4% and 16%).
for (let n = 0; n < 24; n++) {
  const share = [0.01, 0.03, 0.05, 0.08, 0.12, 0.15, 0.2, 0.3][n % 8];
  const base = hsl(0, 0, 0.2 + prng() * 0.6);
  const speck = hsl(prng() * 360, 1, 0.5);
  add('specks', cover(() => (prng() < share ? speck : noisy(base, 6))));
}
// Gradients between two random colours.
for (let n = 0; n < 24; n++) {
  const a = randomColour();
  const b = randomColour();
  add('gradient', cover((x, y) => mix(a, b, (x + y) / (2 * SIDE - 2))));
}
// Blobs of random colours over a random background.
for (let n = 0; n < 40; n++) {
  const background = randomColour();
  const blobs = Array.from({ length: 1 + int(4) }, () => ({
    x: prng() * SIDE,
    y: prng() * SIDE,
    r: 3 + prng() * 12,
    colour: randomColour()
  }));
  add(
    'blobs',
    cover((x, y) => {
      const blob = blobs.find((b) => Math.hypot(x - b.x, y - b.y) < b.r);
      return noisy(blob ? blob.colour : background, 16);
    })
  );
}
// Noise of every colour.
for (let n = 0; n < 6; n++) add('noise', cover(() => [int(256), int(256), int(256), 255]));
// Transparent areas: below 128 alpha a pixel is skipped.
for (let n = 0; n < 8; n++) {
  const colour = randomColour();
  add('alpha', cover((x, y) => (x < 4 + n * 3 ? [...colour.slice(0, 3), [0, 64, 127, 128][n % 4]] : colour) as Rgba));
}
add('transparent', cover(() => [200, 30, 30, 0]));
if (covers.length !== 200) throw new Error(`${covers.length} covers, not 200`);

const toBase64 = (pixels: Uint8ClampedArray) => Buffer.from(pixels).toString('base64');

const themes = ['light', 'dark'] as const;

const accents = ACCENT_PRESETS.map((preset) => ({
  id: preset.id,
  light: accentTokens(preset.id, 'light'),
  dark: accentTokens(preset.id, 'dark')
}));

const coverAccents = [
  ...Array.from({ length: 120 }, () => ({ hue: prng() * 360, vividness: prng() * 1.4 - 0.2 })),
  { hue: 0, vividness: 0 },
  { hue: 359.999, vividness: 1 },
  { hue: 264, vividness: 1 }
].map((cover) => ({ cover, ...Object.fromEntries(themes.map((t) => [t, coverAccentTokens(cover, t)])) }));

const hex = () => `#${int(0x1000000).toString(16).padStart(6, '0')}`;
const swatch = () => ({ hex: hex(), hsl: [0, 0, 0], population: 1 });
const palettes = [
  ...Array.from({ length: 80 }, () => ({
    ...(prng() < 0.6 ? { DarkVibrant: swatch() } : {}),
    ...(prng() < 0.6 ? { Vibrant: swatch() } : {}),
    ...(prng() < 0.6 ? { Muted: swatch() } : {})
  })),
  {},
  { Muted: { hex: '#808080', hsl: [0, 0, 0.5], population: 1 } },
  { Vibrant: { hex: '#ff0000', hsl: [0, 1, 0.5], population: 1 } }
].map((palette) => ({ palette, glow: coverGlow(palette as NodeVibrantPalette) }));

const out = {
  covers: covers.map(({ kind, pixels }) => ({ kind, pixels: toBase64(pixels), tone: coverToneOf(pixels) })),
  accents,
  coverAccents,
  frameShades: FRAME_SHADES,
  palettes
};
process.stdout.write(JSON.stringify(out));
