/*
 * Oracle: the duels the user earns, as `utils/duelTickets.ts`, `utils/duelQueue.ts` and
 * `hooks/useDuelInvite.tsx` (3.0.5) keep them, for the Rust port (crates/nemora-app/tests/duels_oracle.rs).
 * Regenerate with `tools/oracle/run.ps1 -Name duels -Old E:\NemoraReborn\apps\desktop`.
 *
 * Random lives: full listens, answers of the core that come late or fail, searches for a playable
 * duel, duels played. Written down after each step: what the core is asked and the saved slice.
 * A search and a pick are not mixed in one moment: the view's search puts back the tickets it began
 * with, so one earned meanwhile is lost there; that is kept, and is in the record.
 */
import { clock, fresh, passTo } from './playback/env';
import useDuelInvite from './playback/hooks/useDuelInvite';
import { runEffects } from './playback/react';
import { open, store } from './playback/store';
import { getDuelTickets, peekFirstAliveDuelPair, setDuelTickets } from './playback/utils/duelQueue';
import storage from './playback/utils/localStorage';

// mulberry32: only generates the inputs.
let seed = 20261217;
const prng = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];
const chance = (p: number) => prng() < p;

const aSong = () => `s${int(90)}`;
const someTickets = () =>
  Array.from({ length: pick([0, 1, 1, 3, 3, 33, 60]) }, () =>
    chance(0.9) ? { anchorSongId: aSong(), earnedAt: int(1e6), more: 1 } : pick([null, 'x', {}, { anchorSongId: 's1' }, { anchorSongId: 5, earnedAt: 1 }, { anchorSongId: '', earnedAt: 1 }, ['a', 'b']])
  );
const somePairs = () => Array.from({ length: int(4) }, () => (chance(0.5) ? [aSong(), aSong()] : pick([[aSong()], [1, 2], null, 'ab', ['', 'b']])));

/** `consumeQueuedDuel` of EloDuelPrompt.tsx. */
const useUp = (song: string) => {
  const tickets = getDuelTickets();
  if (tickets.length === 0 || !song) return;
  if (tickets[0].anchorSongId !== song) return;
  setDuelTickets(tickets.slice(1));
};

const life = async () => {
  type Question = { at: number; resolve: (v: unknown) => void; reject: (e: unknown) => void };
  let waiting: Question[] = [];
  let asks: unknown[] = [];
  let asked = 0;
  const later = (...what: unknown[]) => {
    asks.push(structuredClone(what));
    return new Promise((resolve, reject) => waiting.push({ at: asked++, resolve, reject }));
  };
  fresh({ eloDuels: { getDuelPair: (song: string) => later('pair', song), selectDuelAnchor: (candidates: unknown, taken: unknown) => later('pick', candidates, taken) } }, {});
  const duels = {
    frequency: pick(['normal', 'rare', 'frequent', 'frequent', 'frequent', 'off', 'often']),
    lastInviteAt: 0,
    listensSinceInvite: int(4),
    pendingDuels: int(4),
    pendingDuelTickets: chance(0.8) ? someTickets() : null,
    duelAnchorCandidates: chance(0.7) ? [{ songId: 's1', listenedAt: 5 }, null, { songId: 's2' }, { songId: 's3', listenedAt: 7 }] : 'none',
    pendingDuelPairs: chance(0.5) ? somePairs() : []
  };
  open({ duels });
  const look = (op: unknown[]) => {
    const step = structuredClone({ now: Date.now(), op, asks, duels: store.state.localStorage.duels });
    asks = [];
    return step;
  };
  useDuelInvite();
  runEffects();
  await passTo(clock.now);
  const steps = [look(['start', duels])];
  for (let i = 0; i < 50; i += 1) {
    const roll = prng();
    let op: unknown[];
    if (waiting.length > 0 && roll < 0.4) {
      const [question] = waiting.splice(int(waiting.length), 1);
      op = ['answer', question.at, pick([null, null, aSong(), aSong(), aSong(), { error: 'gone' }])];
      if (typeof op[2] === 'object' && op[2]) question.reject('gone');
      else question.resolve(op[2]);
    } else if (roll < 0.85) {
      op = ['heard', chance(0.95) ? aSong() : ''];
      const detail = [{ dataType: 'songs/listeningData/fullSongListens', eventData: [{ data: [op[1]] }] }];
      document.dispatchEvent(Object.assign(new Event('app/dataUpdates'), { detail }));
    } else if (roll < 0.91) {
      op = ['search'];
      void peekFirstAliveDuelPair();
    } else if (roll < 0.97) {
      op = ['played', chance(0.7) ? (getDuelTickets()[0]?.anchorSongId ?? '') : aSong()];
      useUp(op[1] as string);
    } else {
      op = ['frequency', pick(['normal', 'frequent', 'off'])];
      storage.duels.setDuelsData('frequency', op[1]);
    }
    await passTo(clock.now);
    steps.push(look(op));
    clock.now += pick([1, 1000]);
  }
  return steps;
};

const main = async () => {
  const lives = [];
  for (let i = 0; i < 40; i += 1) lives.push(await life());
  process.stdout.write(JSON.stringify(lives));
};
void main().catch((error) => process.stderr.write(String(error.stack)));
