/*
 * Oracle: AI agent bridge (`other/agentBridge.ts` and `registerAgentBridge` in `App.tsx`, 3.0.5)
 * running over the real playback hooks in `tools/oracle/playback/` on a virtual clock.
 * Regenerate with `tools/oracle/run.ps1 -Name agents -Old E:\NemoraReborn\apps\desktop`.
 *
 * Produces:
 * - `edgeCases`: a deterministic life covering every method, error text, notice, open page,
 *   unicode/large/malformed parameter, settled timeout (30*50 + 50 ms), and concurrent wait_change.
 * - `lives`: 35 randomized lives mixing agent requests, engine events, library answers, user
 *   actions, and time advances.
 */
import { clock, fresh, passTo, texts } from './playback/env';
import { App } from './playback/App';
import { boot, player } from './playback/app/bootstrap';
import { answerWith } from './playback/ipc';
import { smartShuffleData } from './playback/other/smartShuffle';
import { songSoundStore } from './playback/other/songSound';
import { versionStore } from './playback/other/soundEffects';
import { runEffects } from './playback/react';
import { dispatch, open, store } from './playback/store';
import { tell } from './playback/tauriEvent';
import { registerAgentBridge, runAgentRequest } from './agents/other/agentBridge';

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Any = any;

const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261228);
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];
const chance = (p: number) => prng() < p;

let draws: number[] = [];
const shuffleDraws = makePrng(19);
Math.random = () => {
  const value = shuffleDraws();
  draws.push(value);
  return value;
};

const SONGS = ['a', 'b', 'c', 'd', 'e', 'f', 'g:2', 'h:v7'];
const AGENTS = ['claude-code', 'Reever', 'Кино-бот', 'ボット'];
const TITLES: Record<string, { title: string; artists: { name: string }[]; album: { name: string } | null }> = {
  a: { title: '春の夜', artists: [{ name: 'Кино' }, { name: '星野源' }], album: { name: 'Звезда' } },
  b: { title: 'Song b', artists: [{ name: 'Artist B' }], album: { name: 'Album B' } },
  c: { title: '', artists: [], album: null },
  d: { title: 'Track D', artists: [{ name: 'D1' }, { name: '' }], album: { name: '' } },
  e: { title: 'Ночь', artists: [{ name: 'Виктор' }], album: { name: 'Альбом' } },
  f: { title: 'F', artists: [{ name: 'F' }], album: { name: 'F' } },
  'g:2': { title: 'G Remix', artists: [{ name: 'G' }], album: { name: 'G LP' } },
  'h:v7': { title: 'H Slowed', artists: [{ name: 'H' }], album: { name: 'H EP' } }
};

const makeSongData = (id: string, duration = 200) => {
  const meta = TITLES[id] ?? { title: `Song ${id}`, artists: [{ name: `Art ${id}` }], album: { name: `Alb ${id}` } };
  return {
    songId: id,
    title: meta.title,
    artists: meta.artists,
    album: meta.album,
    path: `nemora://songs/${id.replace(':', '-')}.mp3`,
    duration,
    version: id.includes(':v')
      ? { id: 7, songId: id.split(':')[0], name: 'My mix', semitones: -2, keepPitch: false, reverb: 0.35, size: 'hall' }
      : null
  };
};

const smartData = () => ({
  weights: Object.fromEntries(SONGS.map((id) => [id, pick([0.05, 0.4, 0.9, 1])])),
  pairFeedback: []
});

interface Session {
  start: Any;
  step: (fn: () => unknown[] | null, until?: number) => Promise<void>;
  agentReq: (method: string, params: Record<string, unknown>, agent?: string) => unknown[];
  engineSays: (forcedKind?: string) => unknown[] | null;
  answerNext: (okOverride?: Any) => unknown[] | null;
  setSmart: (hasInfluence: boolean) => void;
  waitingCount: () => number;
  app: ReturnType<typeof App>;
  steps: Any[];
  finish: () => Any;
}

const createLife = async (init: {
  queue: string[];
  currentSongIndex: number | null;
  lastSong: string;
  isRepeating: string;
  isShuffling: boolean;
  isTierShuffling: boolean;
  volume: { isMuted: boolean; value: number };
  smartInfluence: boolean;
}): Promise<Session> => {
  let engineCalls: Any[][] = [];
  let asks: unknown[][] = [];
  let answers: Any[] = [];
  let opens: Any[] = [];
  let notices: Any[] = [];
  let nextReqId = 1;

  const ask = (...what: unknown[]) => {
    asks.push(what);
  };

  let waiting: { at: number; what: string; about: string; resolve: (v: unknown) => void; reject: (e: unknown) => void }[] = [];
  let asked = 0;
  const later = (what: string, about: string) => {
    ask(what, about);
    return new Promise((resolve, reject) => waiting.push({ at: asked++, what, about, resolve, reject }));
  };
  let smart = { hasInfluence: init.smartInfluence, data: smartData() };
  let isTurningOn = false;
  const listens = new Proxy({}, { get: () => () => undefined });
  const api = {
    playerControls: { songPlaybackStateChange: () => undefined },
    quitEvent: { beforeQuitEvent: () => undefined },
    windowControls: listens,
    fullscreen: listens,
    audioLibraryControls: {
      getSong: (id: string) => later('song', id),
      checkForStartUpSongs: async () => null,
      recordPlaySession: async () => undefined
    },
    songUpdates: { healSongForPlayback: (song?: string) => later('repair', song ?? '') },
    unknownSource: { getSongFromUnknownSource: (path: string) => later('file', path) },
    tierlistsData: {
      getTierlistData: async () => {
        ask('smart', true);
        isTurningOn = true;
        return [{ influencesShuffle: smart.hasInfluence }];
      },
      getMegaShuffleData: async () => {
        if (!isTurningOn) ask('smart', false);
        isTurningOn = false;
        return smart.data;
      }
    }
  };
  texts.written = () => undefined;

  let engine = { current: 0, queued: 0, loaded: false, asked: false, playing: false, sought: null as number | null, queuedLoaded: false };
  answerWith((name, args) => {
    const call = [name.replace('engine_', ''), ...Object.values(args ?? {})] as Any[];
    engineCalls.push(call);
    if (name === 'engine_load') {
      engine = { current: call[1], queued: 0, loaded: false, asked: call[3], playing: false, sought: null, queuedLoaded: false };
    }
    if (name === 'engine_queue_next') {
      engine.queued = call[1];
      engine.queuedLoaded = false;
      return call[2] ? `nemora://songs/${(call[2] as string).replace(':', '-')}.mp3?v=1` : null;
    }
    if (name === 'engine_play') engine.asked = true;
    if (name === 'engine_pause') engine.asked = false;
    if (name === 'engine_seek') engine.sought = call[1];
    if (name === 'engine_stop') engine = { ...engine, current: 0, queued: 0, loaded: false, asked: false, playing: false };
    return undefined;
  });

  const tokens: number[] = [];
  const tokenOf = (token: number) => {
    if (token === 0) return 0;
    if (!tokens.includes(token)) tokens.push(token);
    return tokens.indexOf(token) + 1;
  };
  const drainEngineCalls = () => {
    const calls: Any[][] = [];
    for (const call of engineCalls) {
      const last = calls.at(-1);
      if (call[0] === 'load' && last?.[0] === 'load' && last[2] === call[2]) calls.pop();
      calls.push(call);
    }
    engineCalls = [];
    return calls.map((call) =>
      call[0] === 'load' || call[0] === 'queue_next' ? [call[0], tokenOf(call[1]), ...call.slice(2)] : call
    );
  };

  const saved = {
    playback: {
      currentSong: { songId: init.lastSong, stoppedPosition: 0 },
      isRepeating: init.isRepeating,
      isShuffling: init.isShuffling,
      isTierShuffling: init.isTierShuffling,
      volume: init.volume,
      playbackRate: 1
    },
    queue: { currentSongIndex: init.currentSongIndex, queue: init.queue, queueType: 'songs' }
  };

  fresh(api, {});
  open(saved);
  smartShuffleData.current = { weights: {}, pairFeedback: [] } as never;
  versionStore.setState(() => null);
  songSoundStore.setState(() => ({}));
  boot();
  const app = App(
    () => undefined,
    () => undefined
  );
  const unregister = registerAgentBridge({
    playSong: app.playSong,
    createQueue: app.createQueue,
    togglePlay: app.toggleSongPlayback,
    next: () => app.handleSkipForwardClick('USER_SKIP'),
    previous: app.handleSkipBackwardClick,
    seek: app.updateSongPosition,
    setVolume: app.updateVolume,
    setMuted: app.toggleMutedState,
    setRepeat: app.toggleRepeat,
    setShuffle: (on?: boolean) => dispatch({ type: 'TOGGLE_SHUFFLE_STATE', data: on } as never),
    setSmartShuffle: app.toggleTierShuffle,
    updateQueue: (index, q) => app.updateQueueData(index, q, false, false),
    playAt: (index) => app.changeQueueCurrentSongIndex(index),
    open: (page, data) => opens.push(data === undefined ? { page } : { page, data }),
    notify: (text, icon) => notices.push({ text, icon: icon ?? 'smart_toy' })
  });
  runEffects();
  await passTo(clock.now);

  const drain = () => {
    const out = {
      now: clock.now,
      calls: drainEngineCalls(),
      asks: asks.splice(0),
      draws: draws.splice(0),
      answers: answers.splice(0),
      opens: opens.splice(0),
      notices: notices.splice(0)
    };
    return out;
  };

  const start = { now: clock.now, saved, smart: structuredClone(smart), after: drain() };
  const steps: Any[] = [];

  const agentReq = (method: string, params: Record<string, unknown>, agent = 'claude-code') => {
    const id = nextReqId++;
    const savedParams = structuredClone(params);
    void runAgentRequest(method, params, agent).then(
      (ok) => answers.push({ id, method, ok: structuredClone(ok) }),
      (err) => answers.push({ id, method, error: err instanceof Error ? err.message : String(err) })
    );
    return ['agent', id, method, savedParams, agent];
  };

  const engineSays = (forcedKind?: string): unknown[] | null => {
    if (!engine.current) return null;
    const token = tokens.indexOf(engine.current) + 1;
    if (!token) return null;
    const say = (kind: string, more: object, of = engine.current) => {
      const event = { kind, token: of, ...more };
      tell(event);
      return ['engine', { ...event, token: tokens.indexOf(of) + 1 }];
    };
    if (forcedKind === 'loaded' || (!forcedKind && !engine.loaded)) {
      if (!forcedKind && chance(0.1)) return say('error', { message: 'cannot open' });
      engine.loaded = true;
      return say('loaded', { duration: forcedKind ? 200 : pick([200, 185.4, 0]) });
    }
    if (forcedKind === 'seeked' || (!forcedKind && engine.sought !== null)) {
      const position = engine.sought ?? 0;
      engine.sought = null;
      return say('seeked', { position });
    }
    if (forcedKind === 'playstate' || (!forcedKind && engine.asked !== engine.playing)) {
      engine.playing = engine.asked;
      return say(engine.asked ? 'playing' : 'paused', { position: forcedKind ? 0 : pick([0, 3.24, 12.66]) });
    }
    if (forcedKind === 'position') {
      return say('position', { position: 15.25 });
    }
    if (!forcedKind && engine.queued && !engine.queuedLoaded && chance(0.4)) {
      engine.queuedLoaded = true;
      return say('loaded', { duration: 190 }, engine.queued);
    }
    if (!forcedKind && (!engine.playing || chance(0.6))) {
      return say('position', { position: pick([0.45, 4.1, 12.65, 61.34, 180.0]) });
    }
    if (!forcedKind) {
      const next = engine.queued && chance(0.85) ? engine.queued : null;
      const ended = engine.current;
      engine = next
        ? { ...engine, current: next, queued: 0, loaded: engine.queuedLoaded, queuedLoaded: false, sought: null }
        : { ...engine, playing: false, asked: false, queued: 0 };
      tell({ kind: 'ended', token: ended, next });
      return ['engine', { kind: 'ended', token: tokens.indexOf(ended) + 1, next: next ? tokens.indexOf(next) + 1 : null }];
    }
    return null;
  };

  const answerNext = (okOverride?: Any): unknown[] | null => {
    if (waiting.length === 0) return null;
    const [question] = waiting.splice(0, 1);
    const answer = okOverride !== undefined ? okOverride : question.what === 'song' ? makeSongData(question.about) : question.what === 'repair' ? false : null;
    question.resolve(answer);
    return ['answer', question.at, { ok: answer }];
  };

  const step = async (fn: () => unknown[] | null, until = clock.now) => {
    const op = fn();
    if (!op) return;
    await passTo(until);
    steps.push({ op: structuredClone(op), ...drain() });
  };

  return {
    start,
    step,
    agentReq,
    engineSays,
    answerNext,
    setSmart: (hasInfluence: boolean) => {
      smart = { hasInfluence, data: smartData() };
    },
    waitingCount: () => waiting.length,
    app,
    steps,
    finish: () => {
      unregister();
      return { start, steps };
    }
  };
};

// ----- Deterministic edge-case life --------------------------------------------------------------
const buildEdgeCases = async () => {
  const s = await createLife({
    queue: [],
    currentSongIndex: null,
    lastSong: '',
    isRepeating: 'false',
    isShuffling: false,
    isTierShuffling: false,
    volume: { isMuted: false, value: 80 },
    smartInfluence: true
  });

  // Empty player: now, queue, pause, resume, queue_clear, unknown method.
  await s.step(() => s.agentReq('now', {}));
  await s.step(() => s.agentReq('queue', {}));
  await s.step(() => s.agentReq('queue_clear', {}));
  await s.step(() => s.agentReq('frobnicate', {}));

  // Validation errors on play, seek, volume, shuffle, queue_add, queue_move, open, notify.
  await s.step(() => s.agentReq('play', {}));
  await s.step(() => s.agentReq('play', { songIds: ['a', 123] }));
  await s.step(() => s.agentReq('play', { songIds: [] }));
  await s.step(() => s.agentReq('seek', { seconds: '10' }));
  await s.step(() => s.agentReq('seek', { seconds: null }));
  await s.step(() => s.agentReq('volume', { percent: '50' }));
  await s.step(() => s.agentReq('shuffle', { mode: 'random' }));
  await s.step(() => s.agentReq('shuffle', {}));
  await s.step(() => s.agentReq('queue_add', { songIds: 'a' }));
  await s.step(() => s.agentReq('queue_move', { from: '0', to: 1 }));
  await s.step(() => s.agentReq('queue_move', { from: 0, to: '1' }));
  await s.step(() => s.agentReq('queue_move', { from: 0, to: 0 })); // empty queue -> out of bounds
  await s.step(() => s.agentReq('notify', {}));
  await s.step(() => s.agentReq('notify', { text: '' }));
  await s.step(() => s.agentReq('notify', { text: null }));
  await s.step(() => s.agentReq('open', {}));
  await s.step(() => s.agentReq('open', { page: 'unknown_page' }));

  // All 17 open pages + all 5 missing/empty/non-string id errors.
  for (const page of ['home', 'songs', 'albums', 'artists', 'playlists', 'genres', 'queue', 'lyrics', 'stats', 'taste_map', 'tierlists', 'settings']) {
    await s.step(() => s.agentReq('open', { page }));
  }
  for (const page of ['song', 'album', 'artist', 'genre', 'playlist']) {
    await s.step(() => s.agentReq('open', { page }));
    await s.step(() => s.agentReq('open', { page, id: '' }));
    await s.step(() => s.agentReq('open', { page, id: 42 }));
    await s.step(() => s.agentReq('open', { page, id: `id-${page}-Кино-春` }));
  }

  // notify: unicode, >200 char slice, number & boolean coercion.
  await s.step(() => s.agentReq('notify', { text: 'Привет мир! 春の夜' }, 'Кино-бот'));
  await s.step(() => s.agentReq('notify', { text: 'Я'.repeat(250) }, 'claude-code'));
  await s.step(() => s.agentReq('notify', { text: 42 }, 'Reever'));
  await s.step(() => s.agentReq('notify', { text: true }, 'Reever'));

  // play single song (notice: "playing a song") & settled poll until engine loads + plays.
  await s.step(() => s.agentReq('play', { songIds: ['a'] }, 'Reever'));
  await s.step(() => ['wait', 50], clock.now + 50);
  await s.step(() => s.answerNext(makeSongData('a', 210.44)));
  await s.step(() => s.engineSays('loaded'));
  await s.step(() => s.engineSays('playstate'));
  await s.step(() => ['wait', 150], clock.now + 150);

  // play multiple songs with startIndex clamped (99 -> last, -5 -> 0) and versioned song h:v7.
  await s.step(() => s.agentReq('play', { songIds: ['a', 'b', 'h:v7'], startIndex: 99 }));
  await s.step(() => s.answerNext(makeSongData('h:v7', 195.25)));
  await s.step(() => s.engineSays('loaded'));
  await s.step(() => s.engineSays('playstate'));
  await s.step(() => ['wait', 150], clock.now + 150);
  await s.step(() => s.agentReq('now', {}));
  await s.step(() => s.agentReq('queue', {}));

  // play with startIndex: -5 (clamped to 0) and shuffle: true.
  await s.step(() => s.agentReq('play', { songIds: ['a', 'b', 'c', 'd'], startIndex: -5, shuffle: true }));
  await s.step(() => s.answerNext());
  await s.step(() => s.engineSays('loaded'));
  await s.step(() => s.engineSays('playstate'));
  await s.step(() => ['wait', 150], clock.now + 150);

  // pause and resume.
  await s.step(() => s.agentReq('pause', {}));
  await s.step(() => s.engineSays('playstate'));
  await s.step(() => ['wait', 150], clock.now + 150);
  await s.step(() => s.agentReq('resume', {}));
  await s.step(() => s.engineSays('playstate'));
  await s.step(() => ['wait', 150], clock.now + 150);

  // seek valid (settles fast) & seek past duration (times out after 30*50 + 50 = 1550ms!).
  await s.step(() => s.agentReq('seek', { seconds: 42.34 }));
  await s.step(() => s.engineSays('seeked'));
  await s.step(() => ['wait', 100], clock.now + 100);
  await s.step(() => s.agentReq('seek', { seconds: 9999 }));
  await s.step(() => ['wait', 1600], clock.now + 1600);

  // previous when position > 5 (rewinds to 0, settles via currentTime < at - 1) vs position <= 5 (skips track).
  await s.step(() => s.agentReq('previous', {}));
  await s.step(() => s.engineSays('seeked'));
  await s.step(() => ['wait', 100], clock.now + 100);
  await s.step(() => s.agentReq('previous', {}));
  await s.step(() => s.answerNext());
  await s.step(() => s.engineSays('loaded'));
  await s.step(() => s.engineSays('playstate'));
  await s.step(() => ['wait', 150], clock.now + 150);

  // next.
  await s.step(() => s.agentReq('next', {}));
  await s.step(() => s.answerNext());
  await s.step(() => s.engineSays('loaded'));
  await s.step(() => s.engineSays('playstate'));
  await s.step(() => ['wait', 150], clock.now + 150);

  // volume clamping & rounding (-10 -> 0, 150 -> 100, 42.6 -> 43).
  for (const percent of [-10, 150, 42.6]) {
    await s.step(() => s.agentReq('volume', { percent }));
    await s.step(() => ['wait', 100], clock.now + 100);
  }

  // mute (omitted -> true, null -> true, false -> false, true -> true).
  for (const params of [{}, { muted: null }, { muted: false }, { muted: true }]) {
    await s.step(() => s.agentReq('mute', params));
    await s.step(() => ['wait', 100], clock.now + 100);
  }

  // repeat (one, all, off, garbage -> off).
  for (const params of [{ mode: 'one' }, { mode: 'all' }, { mode: 'off' }, { mode: 'bogus' }]) {
    await s.step(() => s.agentReq('repeat', params));
    await s.step(() => ['wait', 100], clock.now + 100);
  }

  // shuffle: shuffle, off, smart (with influence), off, smart (no influence -> times out at 1550ms).
  for (const mode of ['shuffle', 'off', 'smart', 'off']) {
    await s.step(() => s.agentReq('shuffle', { mode }));
    await s.step(() => ['wait', 150], clock.now + 150);
  }
  s.setSmart(false);
  await s.step(() => ['smartConfig', false]);
  await s.step(() => s.agentReq('shuffle', { mode: 'smart' }));
  await s.step(() => ['wait', 1600], clock.now + 1600);

  // queue_add (append & next: true), queue_remove (current error, duplicates, string coercion, negative < current, non-array), queue_move (out of bounds, valid, duplicate id), queue_clear.
  await s.step(() => s.agentReq('queue_add', { songIds: ['e', 'f'] }));
  await s.step(() => s.agentReq('queue_add', { songIds: ['g:2', 'a'], next: true }));
  await s.step(() => s.agentReq('queue', {}));
  // Remove playing song -> error.
  const curIdx = store.state.localStorage.queue.currentSongIndex ?? 0;
  await s.step(() => s.agentReq('queue_remove', { positions: [curIdx] }));
  // Non-array positions -> removes 0.
  await s.step(() => s.agentReq('queue_remove', { positions: 'bad' }));
  // Valid remove with duplicate and string-number coercion + out-of-range.
  const otherIdx = curIdx === 0 ? 1 : 0;
  await s.step(() => s.agentReq('queue_remove', { positions: [otherIdx, String(otherIdx), 999] }));
  await s.step(() => s.agentReq('queue', {}));
  // queue_move out of bounds & valid move.
  await s.step(() => s.agentReq('queue_move', { from: -1, to: 0 }));
  await s.step(() => s.agentReq('queue_move', { from: 0, to: 99 }));
  await s.step(() => s.agentReq('queue_move', { from: 0, to: 2 }));
  await s.step(() => s.agentReq('queue', {}));
  // queue_clear keeps only playing song.
  await s.step(() => s.agentReq('queue_clear', {}));
  await s.step(() => s.agentReq('queue', {}));

  // Concurrent wait_change: one short timeout (clamped from 0.2 -> 1s), one longer (5s), one clamped from -5 -> 1s, one clamped from 999 -> 600s.
  await s.step(() => s.agentReq('queue_add', { songIds: ['e', 'f'] }));
  await s.step(() => s.agentReq('wait_change', { timeoutSeconds: 0.2 }));
  await s.step(() => s.agentReq('wait_change', { timeoutSeconds: -5 }));
  await s.step(() => s.agentReq('wait_change', { timeoutSeconds: '5' }));
  await s.step(() => s.agentReq('wait_change', { timeoutSeconds: 999 }));
  // Advance 1000ms: the two 1s waiters time out with changed=false!
  await s.step(() => ['wait', 1000], clock.now + 1000);
  // Now trigger next song: the two remaining waiters resolve together with changed=true!
  await s.step(() => s.agentReq('next', {}));
  await s.step(() => s.answerNext());
  await s.step(() => s.engineSays('loaded'));
  await s.step(() => s.engineSays('playstate'));
  await s.step(() => ['wait', 150], clock.now + 150);

  return s.finish();
};

// ----- Randomized lives --------------------------------------------------------------------------
const randomLife = async () => {
  const queue = SONGS.filter(() => chance(0.65));
  const isTierShuffling = chance(0.2);
  const s = await createLife({
    queue,
    currentSongIndex: queue.length > 0 && chance(0.9) ? int(queue.length) : null,
    lastSong: chance(0.6) ? pick(SONGS) : '',
    isRepeating: pick(['false', 'false', 'repeat', 'repeat-1']),
    isShuffling: !isTierShuffling && chance(0.3),
    isTierShuffling,
    volume: { isMuted: chance(0.15), value: pick([0, 35, 70, 100]) },
    smartInfluence: chance(0.8)
  });

  const randomAgent = (): unknown[] => {
    const q = store.state.localStorage.queue;
    const agent = pick(AGENTS);
    const roll = int(100);
    if (roll < 8) return s.agentReq('now', {}, agent);
    if (roll < 14) return s.agentReq('queue', {}, agent);
    if (roll < 22) {
      const timeoutSeconds = pick([1, 2, 3, 0, -2, 0.5, 999, undefined]);
      // Pass current songId or omit so 3.0.5 and Rust both wait for a real change or timeout.
      const cur = store.state.currentSongData?.songId;
      const params: Record<string, unknown> = {};
      if (timeoutSeconds !== undefined) params.timeoutSeconds = timeoutSeconds;
      if (cur && chance(0.5)) params.fromSongId = cur;
      return s.agentReq('wait_change', params, agent);
    }
    if (roll < 34) {
      const ids = chance(0.1) ? [] : SONGS.filter(() => chance(0.5));
      const params: Record<string, unknown> = { songIds: ids.length === 0 && chance(0.7) ? [pick(SONGS)] : ids };
      if (chance(0.4)) params.shuffle = chance(0.5);
      if (chance(0.4)) params.startIndex = pick([-2, 0, 1, 2, 50]);
      return s.agentReq('play', params, agent);
    }
    if (roll < 40) return s.agentReq('pause', {}, agent);
    if (roll < 46) return s.agentReq('resume', {}, agent);
    if (roll < 52) return s.agentReq('next', {}, agent);
    if (roll < 58) return s.agentReq('previous', {}, agent);
    if (roll < 64) return s.agentReq('seek', { seconds: pick([0, 10, 45.5, 190, 500, -5, 'bad']) }, agent);
    if (roll < 70) return s.agentReq('volume', { percent: pick([-5, 0, 25.4, 77.6, 120, 'bad']) }, agent);
    if (roll < 74) return s.agentReq('mute', pick([{}, { muted: true }, { muted: false }, { muted: null }]), agent);
    if (roll < 78) return s.agentReq('repeat', { mode: pick(['off', 'all', 'one', 'weird']) }, agent);
    if (roll < 83) {
      const mode = pick(['off', 'shuffle', 'smart', 'bad']);
      const before = q.queueBeforeShuffle;
      // Avoid PlayQueue's documented -1 restore quirk when queue length changed after shuffle.
      if (mode !== 'smart' && store.state.player.isTierShuffling && before?.length && before.length !== q.queue.length) {
        return s.agentReq('now', {}, agent);
      }
      return s.agentReq('shuffle', { mode }, agent);
    }
    if (roll < 87) return s.agentReq('queue_add', { songIds: [pick(SONGS), pick(SONGS)], next: chance(0.5) }, agent);
    if (roll < 90) {
      const pos = q.queue.length > 0 ? pick([0, q.queue.length - 1, q.currentSongIndex ?? 0, 99]) : 0;
      return s.agentReq('queue_remove', { positions: [pos] }, agent);
    }
    if (roll < 93) {
      const from = q.queue.length > 0 ? int(q.queue.length + 1) : 0;
      const to = q.queue.length > 0 ? int(q.queue.length + 1) : 0;
      return s.agentReq('queue_move', { from, to }, agent);
    }
    if (roll < 95) return s.agentReq('queue_clear', {}, agent);
    if (roll < 98) {
      const page = pick(['home', 'queue', 'song', 'artist', 'nope']);
      const params: Record<string, unknown> = { page };
      if (chance(0.7)) params.id = pick(['a', 'Кино', '']);
      return s.agentReq('open', params, agent);
    }
    return s.agentReq('notify', { text: pick(['hello', 'Привет', '', 'x'.repeat(220)]) }, agent);
  };

  const randomUser = (): unknown[] | null => {
    const roll = int(10);
    if (roll < 3) {
      const song = pick(SONGS);
      s.app.playSong(song, true, false, undefined);
      return ['user', 'play', song];
    }
    if (roll < 5) {
      s.app.toggleSongPlayback();
      return ['user', 'toggle'];
    }
    if (roll < 7) {
      s.app.handleSkipForwardClick('USER_SKIP');
      return ['user', 'next'];
    }
    if (roll < 8) {
      s.app.handleSkipBackwardClick();
      return ['user', 'back'];
    }
    if (roll < 9) {
      s.app.clearAudioPlayerData();
      return ['user', 'delete'];
    }
    const data = { ...store.state.currentSongData, title: 'Edited 春' };
    s.app.updateCurrentSongData(() => structuredClone(data));
    return ['user', 'edit', data];
  };

  for (let i = 0; i < 55; i += 1) {
    const roll = prng();
    if (s.waitingCount() > 0 && roll < 0.3) {
      await s.step(() => s.answerNext());
      continue;
    }
    if (roll < 0.55) {
      const produced = s.engineSays();
      if (produced) {
        await s.step(() => produced);
        continue;
      }
    } else if (roll < 0.8) {
      await s.step(() => randomAgent());
      continue;
    } else if (roll < 0.88) {
      const produced = randomUser();
      if (produced) {
        await s.step(() => produced);
        continue;
      }
    }
    const wait = pick([50, 100, 250, 600, 1550, 3000]);
    await s.step(() => ['wait', wait], clock.now + wait);
  }
  // Settle any short timers left at the end of the life.
  await s.step(() => ['wait', 2000], clock.now + 2000);
  return s.finish();
};

const main = async () => {
  const edgeCases = await buildEdgeCases();
  clock.now += 10_000;
  const lives = [];
  for (let i = 0; i < 35; i += 1) {
    lives.push(await randomLife());
    clock.now += 10_000;
  }
  process.stdout.write(JSON.stringify({ edgeCases, lives }));
};
void main();
