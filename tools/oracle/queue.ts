/*
 * Oracle: the play queue's operations as the web view has them (3.0.5, copied unchanged:
 * `app/useQueueOperations.ts`, `other/updateQueueOnSongPlay.tsx`, `other/shuffleQueueRandomly.ts`,
 * `other/megaShuffleQueue.ts`, `other/smartShuffle.ts`), for the Rust port
 * (crates/nemora-app/tests/queue_oracle.rs).
 * Regenerate with `tools/oracle/run.ps1 -Name queue -Old E:\NemoraReborn\apps\desktop`.
 *
 * Random lives of a queue: what is asked, the random numbers it took, and the queue, the shuffle
 * mode, the song played and the notice after it. A place the view leaves empty in the queue (it
 * puts back an order from before a shuffle that the queue has outgrown) is left out: the port
 * never has one.
 */
import { useQueueOperations } from './queue/app/useQueueOperations';
import { reorderRemaining, smartShuffleData, steeringStore } from './queue/other/smartShuffle';
import updateQueueOnSongPlay from './queue/other/updateQueueOnSongPlay';
import { store } from './queue/store';

// mulberry32: only generates the inputs.
const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261220);
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];

let draws: number[] = [];
const shuffleDraws = makePrng(7);
Math.random = () => {
  const value = shuffleDraws();
  draws.push(value);
  return value;
};

const SONGS = Array.from({ length: 12 }, (_, i) => (i < 10 ? `s${i}` : `s${i - 10}:v${i}`));
const someSongs = (most: number) => Array.from({ length: int(most + 1) }, () => pick(SONGS));
/** Mostly every song once, as a list of the library is. */
const aList = () => (prng() < 0.7 ? SONGS.filter(() => prng() < 0.7) : someSongs(9));

const smartData = () => ({
  weights: Object.fromEntries(SONGS.filter(() => prng() < 0.8).map((id) => [id, pick([0.05, 0.4, 0.9, 1])])),
  pairFeedback: prng() < 0.5 ? [{ reason: 'tooDifferent', songAId: pick(SONGS), songBId: pick(SONGS) }] : [],
  held: prng() < 0.4 ? [pick(SONGS)] : undefined,
  artists: prng() < 0.5 ? Object.fromEntries(SONGS.map((id) => [id, [int(3)]])) : undefined
});

let hasInfluence = true;
let fresh = smartData();
(globalThis as Record<string, unknown>).window = {
  api: {
    tierlistsData: {
      getTierlistData: async () => [{ influencesShuffle: hasInfluence }],
      getMegaShuffleData: async () => fresh
    }
  }
};

const settle = () => new Promise<void>((resolve) => setImmediate(resolve));

const life = async () => {
  let played: (string | number | null)[] | null = null;
  let notice: string | null = null;
  store.state.player = { isShuffling: false, isTierShuffling: false };
  store.state.localStorage.queue = { queue: aList(), currentSongIndex: prng() < 0.2 ? null : 0, queueType: 'songs' };
  smartShuffleData.current = smartData() as never;
  steeringStore.setState((state) => ({ ...state, notNow: someSongs(2) }));
  const play = (song: string | undefined, at: number | undefined) => {
    played = [song ?? null, at ?? null];
  };
  const { createQueue, toggleTierShuffle, updateQueueData } = useQueueOperations({
    t: ((key: string) => key) as never,
    addNewNotifications: ([{ id }]) => {
      notice = id;
    },
    changeQueueCurrentSongIndex: (at) => play(store.state.localStorage.queue.queue[at], at),
    playSong: (song, _start, _as, at) => play(song, at),
    setStartReason: () => undefined
  });
  const start = { queue: store.state.localStorage.queue, smart: smartShuffleData.current, notNow: steeringStore.state.notNow };

  const steps: unknown[] = [];
  for (let i = 0; i < 25; i += 1) {
    const { queue } = store.state.localStorage.queue;
    draws = [];
    played = null;
    notice = null;
    let op: unknown[];
    const roll = prng();
    if (roll < 0.15) {
      const id = prng() < 0.5 ? `list${i}` : undefined;
      const shuffle = prng() < 0.5 ? undefined : prng() < 0.5;
      op = ['create', aList(), id, shuffle, prng() < 0.5];
      createQueue([...(op[1] as string[])], 'playlist', shuffle, id, op[4] as boolean);
    } else if (roll < 0.6) {
      const current = prng() < 0.5 ? undefined : prng() < 0.15 ? null : int(queue.length + 1);
      const songs = prng() < 0.4 ? undefined : prng() < 0.6 ? [...queue, ...someSongs(2)] : queue.filter(() => prng() < 0.8);
      const shuffle = prng() < 0.4;
      const before = store.state.localStorage.queue.queueBeforeShuffle;
      const outgrown = !!before && before.length !== (songs ?? queue).length;
      const { currentSongIndex } = store.state.localStorage.queue;
      const isPlaying = current === undefined && (currentSongIndex ?? 0) < (songs ?? queue).length;
      // The view puts the order back over a queue that has outgrown it only with a song playing in
      // it, and never shuffles in the same step (Smart Shuffle throws on an empty place).
      const restore = prng() < 0.35 && (!outgrown || (isPlaying && !shuffle));
      // 'same': the argument left out, which JSON cannot tell from null.
      op = ['update', current === undefined ? 'same' : current, songs, shuffle, prng() < 0.6, restore];
      updateQueueData(current, songs && [...songs], op[3] as boolean, op[4] as boolean, op[5] as boolean);
    } else if (roll < 0.75) {
      hasInfluence = prng() < 0.9;
      fresh = smartData();
      const force = prng() < 0.6 ? undefined : prng() < 0.5;
      op = ['smart', force, hasInfluence, fresh];
      toggleTierShuffle(force);
      await settle();
    } else if (roll < 0.9) {
      const song = prng() < 0.8 && queue.length > 0 ? pick(queue) : pick(SONGS);
      const target = prng() < 0.5 ? undefined : int(queue.length + 1);
      op = ['started', song, prng() < 0.3, target];
      store.state.localStorage.queue = updateQueueOnSongPlay(
        store.state.localStorage.queue as never,
        song,
        op[2] as boolean,
        target
      );
    } else {
      op = ['reorder'];
      reorderRemaining();
    }
    const after = store.state.localStorage.queue;
    const at = after.currentSongIndex;
    // A place past the end stays the one it is.
    const isInside = at !== null && at < after.queue.length;
    const holes = isInside ? after.queue.filter((song, place) => song === undefined && place < at).length : 0;
    store.state.localStorage.queue = {
      ...after,
      queue: after.queue.filter((song) => song !== undefined),
      currentSongIndex: at === null || at < 0 ? null : at - holes
    };
    const [song, from] = (played ?? []) as [string | null, number];
    if (holes > 0 && played) played = [song, from - holes];
    const { isShuffling, isTierShuffling } = store.state.player;
    steps.push({
      op,
      draws,
      queue: store.state.localStorage.queue,
      mode: isTierShuffling ? 'Smart' : isShuffling ? 'Random' : 'Off',
      played,
      notice
    });
  }
  return { start, steps };
};

// The view logs to the console, which here is the oracle's answer.
console.log = () => undefined;

const main = async () => {
  const lives = [];
  for (let i = 0; i < 150; i += 1) lives.push(await life());
  process.stdout.write(JSON.stringify(lives));
};
void main();
