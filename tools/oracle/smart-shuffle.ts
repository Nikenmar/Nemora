/*
 * Oracle: why a song plays where it does, as `other/smartShuffle.ts` (3.0.5) says it, for the Rust
 * port (crates/nemora-app/tests/smart_shuffle_oracle.rs). Regenerate with
 * `tools/oracle/run.ps1 -Name smart-shuffle -Old E:\NemoraReborn\apps\desktop`.
 * The steering, the options and the intensity are checked in the lives of `playback.ts`.
 */
import { clock } from './playback/env';
import { reasonsOf } from './playback/other/smartShuffle';

// mulberry32: only generates the inputs.
let seed = 20261215;
const prng = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = <T>(list: readonly T[]): T => list[Math.floor(prng() * list.length)];
const chance = (p: number) => prng() < p;
/** The edges of every condition, and numbers between them. */
const share = () => (chance(0.3) ? Math.round(prng() * 1000) / 1000 : pick([0, 0.05, 0.3, 0.35, 0.5, 0.75, 0.8, 0.995, 1]));
const DAY = 86_400_000;

const cases = [];
for (let i = 0; i < 800; i += 1) {
  // A day on both sides of midnight: the day is the user's, the clock is UTC's.
  clock.now = Math.floor(prng() * 3 * 365 * DAY) + pick([0, 1]);
  const now = Date.now();
  const back = pick([0, 1, 27, 28, 29, 34, 35, 60, 400, 900]);
  const elo = chance(0.5) ? share() : null;
  const explanation = {
    songId: 'a',
    tier: pick([0, 0.25, 1, share()]),
    tierlist: chance(0.8) ? 'Openings' : null,
    tierName: pick(['S', 'B', '', null]),
    artist: share(),
    elo,
    eloPercentile: elo === null ? null : share(),
    listens: share(),
    fullListens: pick([0, 1, 12]),
    lastDay: pick([null, ...Array.from({ length: 4 }, () => new Date(now - back * DAY).toISOString().slice(0, 10))]),
    freshness: share(),
    skip: pick([1, 1, 0.5]),
    nudge: pick([0, 0.02]),
    rotation: pick([1, 1.29, 1.3, 1.6]),
    fatigue: pick([1, 0.8, 0.79]),
    memory: pick([1, 1.1, 1.11, 1.4]),
    night: pick([1, 1.1, 1.2]),
    confidence: chance(0.5) ? share() : null,
    explored: pick([0, 0.05, 0.06, 0.4]),
    engagement: chance(0.5) ? share() : null,
    ownPicks: pick([0, 1, 2, 5]),
    replays: pick([0, 1, 2, 3]),
    scrubSkips: pick([0, 1, 2, 3]),
    weight: share()
  };
  cases.push({ now, explanation, reasons: reasonsOf(explanation as never) });
}
process.stdout.write(JSON.stringify(cases));
