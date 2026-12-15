/*
 * Oracle: slowed and reverb as the web view has it (3.0.5, copied unchanged:
 * `other/soundEffects.ts`, `other/songSound.ts`, `other/soundTag.ts`, `other/equalizerData.ts`),
 * for the Rust port (crates/nemora-app/tests/sound_oracle.rs).
 * Regenerate with `tools/oracle/run.ps1 -Name sound -Old E:\NemoraReborn\apps\desktop`.
 *
 * The names of many sounds, the equalizer's table, and random lives of the panel: changes of it,
 * songs and versions starting, songs switched to a sound, the old speed setting changed.
 */
import { store, speedChanged } from './sound/store';
import { equalizerBandHertzData, equalizerPresetsData } from './sound/other/equalizerData';
import * as effects from './sound/other/soundEffects';
import { ownVersionOf, saveOwnSound, songSoundStore, switchSongSound } from './sound/other/songSound';
import { playingTag, soundTag, speedTag, versionTag } from './sound/other/soundTag';

// mulberry32: only generates the inputs.
const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261221);
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];

const SEMITONES = [-12, -6, -4, -3.5, -2, -1.5, -0.55, -0.04, 0, 0, 0.25, 0.5, 1, 2, 3.14, 4, 7.35, 12];
const SIZES = ['room', 'hall', 'vast'] as const;
const UNITS = ['st', 'x', '%'] as const;
const NAMES = ['Slowed', 'Slowed + Reverb', 'Original', ' Nightcore ', 'Reverb', 'Reverb + Reverb', 'My mix', 'Омега'];
const aSound = () => ({
  semitones: prng() < 0.7 ? pick(SEMITONES) : Math.round((prng() * 24 - 12) * 100) / 100,
  keepPitch: prng() < 0.3,
  reverb: pick([0, 0, 0.0005, 0.35, 1]),
  size: pick(SIZES)
});

const names = Array.from({ length: 400 }, () => {
  const sound = { ...aSound(), unit: 'st' as const };
  const name = pick(NAMES);
  return {
    sound,
    name,
    tag: soundTag(sound),
    speed: speedTag(sound.semitones),
    version: versionTag({ name, ...sound }),
    preset: effects.presetOf(sound),
    effect: effects.effectName(sound, (id) => `<${id}>`),
    labels: UNITS.map((unit) => effects.speedLabel(sound.semitones, unit))
  };
});

const life = () => {
  const given: Record<string, unknown> = {};
  const player = {
    set varispeed(factor: number) {
      given.varispeed = factor;
    },
    setReverb(reverb: number, size: string) {
      Object.assign(given, { reverb, size });
    }
  };
  const rate = prng() < 0.3 ? pick([0.5, 1.25, 2]) : 1;
  const saved = prng() < 0.5 ? null : JSON.stringify({ ...aSound(), unit: pick(UNITS) });
  localStorage.clear();
  if (saved) localStorage.setItem('nemora.sound', saved);
  store.forget();
  store.state.localStorage.playback.playbackRate = rate;
  store.state.currentSongData = {};
  songSoundStore.setState(() => ({}));
  effects.versionStore.setState(() => null);
  effects.registerSoundPlayer(player);
  const look = () => {
    const playing = effects.versionStore.state;
    const { unit: _, ...heard } = playing?.sound ?? effects.soundStore.state;
    return {
      given: { ...given, speed: store.state.localStorage.playback.playbackRate },
      panel: effects.soundStore.state,
      heard,
      playing: playing && { id: playing.id, name: playing.name, isChanged: playing.isChanged },
      tag: playingTag(),
      own: { ...songSoundStore.state }
    };
  };
  const start = { saved, rate, ...look() };
  const steps = [];
  let told = store.state.localStorage.playback.playbackRate;
  for (let i = 0; i < 25; i += 1) {
    let op: unknown[];
    const roll = prng();
    if (roll < 0.35) {
      const all = aSound();
      const change = Object.fromEntries(Object.entries(all).filter(() => prng() < 0.4));
      op = ['set', change];
      if (Object.keys(change).length > 0) effects.setSound(change);
    } else if (roll < 0.4) {
      op = ['unit', pick(UNITS)];
      effects.setSound({ unit: op[1] as never });
    } else if (roll < 0.65) {
      const songId = pick(['a', 'b', 'b:2', 'a:v4']);
      const version = songId.includes(':v') ? { id: 4, songId: 'a', name: pick(NAMES), ...aSound() } : null;
      op = ['song', songId, version];
      store.state.currentSongData = { songId, version };
      effects.setPlayingVersion((version ?? ownVersionOf(songId) ?? null) as never);
    } else if (roll < 0.85) {
      op = ['switch', pick(['a', 'b', 'b:2', 'c']), prng() < 0.7 ? aSound() : null];
      switchSongSound(op[1] as string, op[2] as never);
    } else if (roll < 0.92) {
      op = ['save own'];
      saveOwnSound();
    } else {
      // Always another speed than the setting has and than the view was last told: only that is a change.
      // Back to 1 over a version with Keep pitch is left out: the view moves only the setting then, and
      // the panel goes on showing a speed that is no longer heard. The port follows it.
      const { keepPitch, semitones } = effects.soundStore.state;
      const isLost = effects.versionStore.state && (!keepPitch || semitones === 0);
      const isBack = told !== 1 && !isLost && store.state.localStorage.playback.playbackRate !== 1 && prng() < 0.6;
      told = isBack ? 1 : 0.5 + prng();
      op = ['speed', told];
      speedChanged(op[1] as number);
    }
    steps.push({ op, after: look() });
  }
  return { start, steps };
};

const lives = Array.from({ length: 200 }, life);
process.stdout.write(
  JSON.stringify({
    names,
    equalizer: {
      bands: Object.entries(equalizerBandHertzData),
      presets: equalizerPresetsData.map(({ title, preset }) => [title, preset])
    },
    lives
  })
);
