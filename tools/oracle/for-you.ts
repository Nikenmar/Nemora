/*
 * Oracle: Home's For you as `other/forYou.ts` (3.0.5) keeps it, for the Rust port
 * (crates/nemora-app/tests/for_you_oracle.rs): which loads ask the core, which answer counts when
 * several are on their way or come out of order, and the texts in three languages. Regenerate with
 * `tools/oracle/run.ps1 -Name for-you -Old E:\NemoraReborn\apps\desktop`.
 */
import i18next, { type TFunction } from 'i18next';

import en from '../../apps/desktop/src/renderer/src/assets/locales/en/en.json';
import ja from '../../apps/desktop/src/renderer/src/assets/locales/ja/ja.json';
import ru from '../../apps/desktop/src/renderer/src/assets/locales/ru/ru.json';
import { clock, passTo } from './playback/env';
import { answerWith } from './playback/ipc';
import * as forYou from './playback/other/forYou';
import { open, store } from './playback/store';
import storage from './playback/utils/localStorage';

// mulberry32: only generates the inputs.
let seed = 20261216;
const prng = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];
const chance = (p: number) => prng() < p;

const DAY = 86_400_000;
const PARTS = ['favourite', 'forgotten', 'new', 'island'] as const;
const aMix = (day: string): forYou.Mix => ({
  day,
  round: int(3),
  songs: Array.from({ length: int(4) }, (_, i) => ({ songId: `s${i}`, part: pick(PARTS) })),
  newArtist: pick([null, '', 'Ado & «Co»']),
  island: pick([null, '', 'Night $& rain'])
});
const aReason = () => ({
  key: pick(['favourite', 'weeksAgo', 'caughtYou', 'plays', 'nothing', ...Object.keys(en.forYou.reason)]).replace(/_(one|few|many|other)$/, ''),
  ...(chance(0.6) ? { count: pick([0, 1, 2, 5, 21]) } : {}),
  ...(chance(0.5) ? { total: int(30) } : {}),
  ...(chance(0.5) ? { name: pick(['', 'YOASOBI']) } : {})
});
const aList = () =>
  Array.from({ length: int(3) }, (_, i) => ({ id: (['rediscover', 'onRepeat', 'calm'] as const)[i], entries: [{ songId: `s${int(3)}`, reason: aReason() }] }));

const life = async () => {
  clock.now += DAY;
  open({});
  forYou.resetForYouStateForTest();
  let waiting: { at: number; name: string; args: Record<string, unknown>; resolve: (v: unknown) => void; reject: (e: unknown) => void }[] = [];
  let asks: unknown[] = [];
  let asked = 0;
  answerWith((name, args) => {
    asks.push({ name, ...args });
    return new Promise((resolve, reject) => waiting.push({ at: asked++, name, args: args ?? {}, resolve, reject }));
  });
  const steps: unknown[] = [];
  for (let i = 0; i < 40; i += 1) {
    const roll = prng();
    let op: unknown[];
    if (waiting.length > 0 && roll < 0.35) {
      const [question] = waiting.splice(int(waiting.length), 1);
      const answer = question.name === 'mix_of_day' ? aMix(String(question.args.today)) : aList();
      op = ['answer', question.at, chance(0.2) ? null : answer];
      if (op[2]) question.resolve(op[2]);
      else question.reject('gone');
    } else if (roll < 0.6) {
      op = ['mix', forYou.today()];
      void forYou.loadMix();
    } else if (roll < 0.7) {
      op = ['new mix', forYou.today()];
      void forYou.loadMix(true);
    } else if (roll < 0.85) {
      op = ['lists'];
      void forYou.loadSmartLists();
    } else if (roll < 0.91) {
      op = ['songs changed'];
      forYou.invalidateForYouCache();
    } else if (roll < 0.97) {
      op = ['setting', ...pick([['isNightShuffleEnabled', chance(0.5)], ['tierShuffleIntensity', pick([0.25, 0.6])]])];
      storage.preferences.setPreferences(op[1] as string, op[2]);
    } else {
      op = ['a day passes'];
      clock.now += DAY;
    }
    await passTo(clock.now);
    steps.push(structuredClone({ op, asks, mix: forYou.mixStore.state, lists: forYou.smartListsStore.state }));
    asks = [];
  }
  return steps;
};

const main = async () => {
  const lives = [];
  for (let i = 0; i < 60; i += 1) lives.push(await life());
  const texts = [];
  for (const [language, strings] of Object.entries({ en, ru, ja })) {
    const i18n = i18next.createInstance();
    i18n.init({
      resources: { en: { translation: en }, [language]: { translation: strings } },
      lng: language,
      fallbackLng: 'en',
      interpolation: { escapeValue: false },
      initAsync: false
    });
    const t = i18n.t as TFunction;
    for (let i = 0; i < 150; i += 1) {
      const mix = aMix('2026-12-15');
      const reason = aReason();
      const part = pick(PARTS);
      texts.push({ language, mix, reason, part, said: [forYou.reasonText(reason, t), forYou.partText(part, mix, t), forYou.mixSummary(mix, t)] });
    }
  }
  process.stdout.write(JSON.stringify({ lives, texts }));
};
void store;
void main().catch((error) => process.stderr.write(String(error.stack)));
