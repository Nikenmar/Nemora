/*
 * Oracle: the view's player over the engine (3.0.5, `other/player.ts`, copied unchanged), for the
 * Rust port (crates/nemora-app/tests/player_oracle.rs).
 * Regenerate with `tools/oracle/run.ps1 -Name player -Old E:\NemoraReborn\apps\desktop`.
 *
 * Random lives of a player on a clock of the oracle's own. Each step is something the application
 * asks, something the engine says (mostly what it would say, sometimes of a track long gone) or
 * time passing. Half the lives run as a real one: the queue is there from the start and the engine says
 * only what it would. Written down after each step: the commands the engine got, the media events and
 * the player's state. Per life, the application plays a track when it is ready or not, and at an
 * end moves on, rewinds or does nothing.
 */
import AudioPlayer from './player/other/player';
import { answerWith } from './player/ipc';
import { changed, store } from './player/store';
import { tell } from './player/tauriEvent';

// mulberry32: only generates the inputs.
const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261219);
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];

// ----- the oracle's clock --------------------------------------------------------------------------
let now = 1000;
let timers: { id: number; at: number; run: () => void }[] = [];
let lastTimer = 0;
const settle = () => new Promise<void>((resolve) => setImmediate(resolve));
Object.defineProperty(globalThis, 'performance', { value: { now: () => now } });
globalThis.setTimeout = ((run: () => void, delay = 0) => {
  timers.push({ id: (lastTimer += 1), at: now + delay, run });
  return lastTimer;
}) as never;
globalThis.clearTimeout = ((id: number) => {
  timers = timers.filter((timer) => timer.id !== id);
}) as never;
const passTo = async (until: number) => {
  await settle();
  for (;;) {
    const at = Math.min(...timers.map((timer) => timer.at));
    if (!(at <= until)) break;
    const [timer] = timers.splice(
      timers.findIndex((t) => t.at === at),
      1
    );
    now = timer.at;
    timer.run();
    await settle();
  }
  now = until;
};

const EVENTS: Record<string, string> = {
  loadstart: 'LoadStart',
  durationchange: 'DurationChange',
  canplay: 'Ready',
  play: 'Play',
  pause: 'Pause',
  timeupdate: 'Time',
  seeking: 'Seeking',
  seeked: 'Seeked',
  ended: 'Ended',
  error: 'Error',
  ratechange: 'SpeedChange'
};
const SONGS = 'a b c d e a b c d e missing broken'.split(' ');
const KINDS = 'loaded loaded playing playing paused position position seeked ended ended ended error'.split(' ');
const urlOf = (song: string) => `nemora://songs/${song}.mp3`;

const life = async () => {
  timers = [];
  let calls: unknown[] = [];
  let events: string[] = [];
  // The engine as the oracle knows it: the track it plays and the one it was told to continue with.
  let engine = { current: 0, queued: 0, loaded: false, asked: false, playing: false };
  const seen: number[] = [];

  answerWith((name, args) => {
    if (name === 'engine_volume' || name === 'engine_equalizer') return undefined;
    calls.push([name.replace('engine_', ''), ...Object.values(args ?? {})]);
    if (name === 'engine_load') {
      if (String(args?.source).includes('refused')) throw new Error('no engine');
      engine = { current: args?.token as number, queued: 0, loaded: false, asked: !!args?.play, playing: false };
      seen.push(engine.current);
    }
    if (name === 'engine_queue_next') {
      if (args?.songId === 'broken') throw new Error('no library');
      engine.queued = args?.token as number;
      if (args?.songId === 'missing') return null;
      return args?.songId ? `${urlOf(args.songId as string)}?v=1` : null;
    }
    if (name === 'engine_play' || name === 'engine_pause') engine.asked = name === 'engine_play';
    return undefined;
  });

  const next = (queue: string[], index: number | null, repeat: string, current: string) => {
    store.state.localStorage.queue = { queue, currentSongIndex: index };
    store.state.player.isRepeating = repeat;
    store.state.currentSongData = { songId: current };
  };
  next([], null, 'false', '');
  store.state.localStorage.playback.playbackRate = 1;
  const player = new AudioPlayer();
  await settle();
  const plausible = prng() < 0.5;
  const autoplay = prng() < 0.8;
  const atEnd = pick(['next', 'next', 'rewind', 'nothing']);

  /** The application moves on as the view does: the queue, then the source. */
  const moveOn = () => {
    const { queue, currentSongIndex } = store.state.localStorage.queue;
    if (currentSongIndex === null || currentSongIndex + 1 >= queue.length) return;
    const song = queue[currentSongIndex + 1];
    next(queue, currentSongIndex + 1, store.state.player.isRepeating, song);
    player.src = `${urlOf(song)}?ts=${now}`;
  };
  for (const name of Object.keys(EVENTS)) player.addEventListener(name, () => events.push(EVENTS[name]));
  if (autoplay) player.addEventListener('canplay', () => void player.play().catch(() => undefined));
  player.addEventListener('ended', () => {
    if (atEnd === 'next') moveOn();
    if (atEnd === 'rewind') {
      player.currentTime = 0;
      void player.play().catch(() => undefined);
    }
  });

  const steps: unknown[] = [];
  /** Steps to take before the next random one: a track taken over and left alone is paused at 1.5 s. */
  let planned: unknown[][] = plausible && !autoplay ? [['play']] : [];
  for (let i = 0; i < 40; i += 1) {
    calls = [];
    events = [];
    let op: unknown[];
    const roll = plausible && prng() < 0.75 ? 1 : prng();
    if (i < 2 && plausible) {
      const queue = Array.from({ length: 4 }, (_, at) => SONGS[(at + lastTimer) % 5]);
      op = i === 0 ? ['queue', queue, 0, pick(['false', 'repeat', 'repeat-1']), queue[0]] : ['source', `${urlOf(store.state.currentSongData.songId)}?ts=0`];
      if (i === 0) {
        next(queue, 0, op[3] as string, queue[0]);
        changed();
      } else player.src = op[1] as string;
    } else if (planned.length > 0 && engine.loaded) {
      op = planned.shift() as unknown[];
      if (op[0] === 'play') void player.play().catch(() => undefined);
    } else if (roll < 0.1) {
      const url = `${urlOf(pick(SONGS))}?ts=${i}`;
      op = ['source', prng() < 0.06 ? '' : prng() < 0.06 ? 'nemora://refused' : url];
      player.src = op[1] as string;
    } else if (roll < 0.2) {
      const queue = Array.from({ length: int(5) }, () => pick(SONGS));
      const index = prng() < 0.1 ? null : int(queue.length + 1);
      const repeat = pick(['false', 'false', 'repeat', 'repeat-1']);
      const current = pick(SONGS);
      op = ['queue', queue, index, repeat, current];
      next(queue, index, repeat, current);
      changed();
    } else if (roll < 0.25) {
      op = ['next'];
      moveOn();
    } else if (roll < 0.32) {
      op = ['play'];
      void player.play().catch(() => undefined);
    } else if (roll < 0.36) {
      op = ['pause'];
      void player.pause();
    } else if (roll < 0.43) {
      op = ['seek', pick([0, 0.5, 10, 33.3, -4])];
      player.currentTime = op[1] as number;
    } else if (roll < 0.46) {
      op = ['speed', pick([1, 0.5, 1.25, 9])];
      // The view changes the speed through its saved setting.
      store.state.localStorage.playback.playbackRate = op[1] as number;
      changed();
    } else if (roll < 0.49) {
      op = ['varispeed', pick([1, 0.8408964152537145, 1.2, 0.1])];
      player.varispeed = op[1] as number;
    } else if (roll < 0.5) {
      op = ['reverb', pick([0, 0.35, 2]), pick(['room', 'hall', 'vast'])];
      player.setReverb(op[1] as number, op[2] as never);
    } else if (roll < 0.62) {
      op = ['wait', pick([1, 40, 250, 1499, 1500, 4000, 5001])];
    } else {
      const stale = seen.length ? pick(seen) : 0;
      let token = prng() < 0.88 ? engine.current : prng() < 0.7 ? engine.queued : stale;
      let kind = pick(KINDS);
      if (plausible) {
        token = engine.current;
        if (!engine.loaded) kind = 'loaded';
        else if (engine.asked !== engine.playing) kind = engine.asked ? 'playing' : 'paused';
        else if (!engine.playing) kind = 'position';
        else {
          kind = pick(['position', 'ended']);
          if (engine.queued && prng() < 0.2) [token, kind] = [engine.queued, 'loaded'];
        }
      }
      if (token === engine.current) {
        if (kind === 'loaded') engine.loaded = true;
        if (kind === 'playing' || kind === 'paused') engine.playing = kind === 'playing';
      }
      const event: Record<string, unknown> = { kind, token };
      if (kind === 'loaded') event.duration = pick([61.5, 200, 0.4]);
      if (['playing', 'paused', 'position', 'seeked'].includes(kind)) event.position = pick([0, 0.02, 12.25, 61]);
      if (kind === 'ended') {
        event.next = engine.queued && prng() < 0.85 ? engine.queued : null;
        if (event.next && token === engine.current) engine = { ...engine, current: engine.queued, queued: 0, playing: true };
      }
      if (kind === 'error') event.message = 'cannot open';
      op = ['engine', event];
      tell(event);
      if (kind === 'ended' && event.next && !autoplay) planned = [['wait', 1499], ['wait', 1], ['play']];
    }
    await passTo(op[0] === 'wait' ? now + (op[1] as number) : now);
    steps.push({
      op,
      calls,
      events,
      state: {
        source: player.src,
        position: player.currentTime,
        duration: Number.isFinite(player.duration) ? player.duration : null,
        paused: player.paused,
        ended: player.ended,
        seeking: player.seeking,
        ready: player.readyState === 4,
        error: player.error?.message ?? null,
        speed: player.playbackRate,
        varispeed: player.varispeed
      }
    });
  }
  player.unsubscribeFromStoreEvents();
  return { start: 0, autoplay, atEnd, steps };
};

const main = async () => {
  const lives = [];
  for (let i = 0; i < 200; i += 1) {
    const start = now;
    lives.push({ ...(await life()), start });
  }
  process.stdout.write(JSON.stringify(lives));
};
void main();
