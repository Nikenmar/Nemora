/**
 * L7 (docs/gpui/04-logic-to-rust.md): the colour logic from the core, in shadow.
 *
 * The view computes every colour itself, as before (`coverTone.ts`, `accentPalette.ts`,
 * `coverLight.ts`), and shows those. The same inputs go to the core's port (`nemora_core::color`),
 * and any colour that comes back different is written to the shadow log (`nemora.shadow.color`, the
 * last 50, and the console). Nothing the view shows depends on the answer. Once the log has stayed
 * empty through a release, the view takes its colours from the core and this file goes.
 */
import { ipc } from '@platform/ipc';

import type { AccentId, CoverAccent } from './accentPalette';
import type { CoverTone } from './coverTone';

export const SHADOW_LOG_KEY = 'nemora.shadow.color';
const LOG_LIMIT = 50;

type Rgb = [number, number, number];
type Tokens = Record<'accent' | 'accent-hover' | 'accent-soft' | 'echo', Rgb>;
type Theme = 'light' | 'dark';

const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Inputs already compared, so a colour drawn on every render is asked for once. */
const asked = new Set<string>();
const ASKED_LIMIT = 2000;

const firstTime = (key: string) => {
  if (asked.has(key)) return false;
  if (asked.size >= ASKED_LIMIT) asked.clear();
  asked.add(key);
  return true;
};

const log = (what: string, detail: string) => {
  try {
    const list = JSON.parse(localStorage.getItem(SHADOW_LOG_KEY) ?? '[]') as unknown[];
    localStorage.setItem(SHADOW_LOG_KEY, JSON.stringify([...list, { at: Date.now(), what, detail }].slice(-LOG_LIMIT)));
  } catch {
    /* a full or blocked storage: the console still has it */
  }
  console.warn(`[colour shadow] ${what}: ${detail}`);
};

const css = (rgb: Rgb) => `rgb(${rgb[0]} ${rgb[1]} ${rgb[2]})`;
const sameTokens = (a: Tokens, b: Tokens) =>
  (['accent', 'accent-hover', 'accent-soft', 'echo'] as const).every((key) => a[key].every((v, i) => v === b[key][i]));
const close = (a: number, b: number) => Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a));

const unanswered = (what: string) => (error: unknown) => console.warn(`[colour shadow] the core did not answer ${what}`, error);

/** A cover's tone, from the pixels it was read from. */
export function shadowCoverTone(pixels: Uint8ClampedArray, tone: CoverTone | null) {
  if (!isTauri) return;
  ipc('color_cover_tone', { pixels: Array.from(pixels) })
    .then((core) => {
      const same =
        core === null || tone === null
          ? core === tone
          : css(core.primary) === tone.primary &&
            css(core.secondary) === tone.secondary &&
            css(core.light) === tone.light &&
            close(core.accent.hue, tone.accent.hue) &&
            close(core.accent.vividness, tone.accent.vividness);
      if (!same) log('cover tone', `view ${JSON.stringify(tone)}, core ${JSON.stringify(core)}`);
    })
    .catch(unanswered('the cover tone'));
}

/** One theme's accent tokens, for a preset or for a cover. */
export function shadowAccentTokens(source: { preset: AccentId } | { cover: CoverAccent }, theme: Theme, tokens: Tokens) {
  if (!isTauri || !firstTime(`accent ${JSON.stringify(source)} ${theme}`)) return;
  const answer =
    'preset' in source
      ? ipc('color_accent_tokens', { id: source.preset, theme })
      : ipc('color_cover_accent_tokens', { cover: source.cover, theme });
  answer
    .then((core) => {
      if (!sameTokens(core, tokens))
        log('accent', `${JSON.stringify(source)} ${theme}: view ${JSON.stringify(tokens)}, core ${JSON.stringify(core)}`);
    })
    .catch(unanswered('the accent'));
}

/** A genre tile's glow from its stored palette. */
export function shadowCoverGlow(palette: NodeVibrantPalette | null | undefined, glow: string | null) {
  const args = {
    darkVibrant: palette?.DarkVibrant?.hex ?? null,
    vibrant: palette?.Vibrant?.hex ?? null,
    muted: palette?.Muted?.hex ?? null
  };
  if (!isTauri || !firstTime(`glow ${JSON.stringify(args)}`)) return;
  ipc('color_cover_glow', args)
    .then((core) => {
      const coreGlow = core ? css(core) : null;
      if (coreGlow !== glow) log('glow', `${JSON.stringify(args)}: view ${glow}, core ${coreGlow}`);
    })
    .catch(unanswered('the glow'));
}
