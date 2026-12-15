/*
 * Oracle: playback as the web view has it (3.0.5), for the Rust port
 * (crates/nemora-app/tests/playback_oracle.rs): the hooks `app/usePlaybackController.tsx`,
 * `app/usePlayerListeners.ts` and `app/useQueueOperations.ts`, the parts of `App.tsx` around them,
 * the player, the listening session, the recovery ladder, the resume position and the sound, all
 * copied, and corrected only where a comment says NATIVE: mistakes of 3.0.5 that the native build does
 * not repeat. Regenerate with `tools/oracle/run.ps1 -Name playback -Old E:\NemoraReborn\apps\desktop`.
 *
 * Random lives of the application on a clock of the oracle's own, from its start to its quit: what
 * the user does, what the engine says (what a real one would), answers of the library that come
 * late or fail, and time. Written down after each step: the engine's commands, what is asked of the
 * rest of the application, and the state.
 *
 * Left out of the record, because only the steps to the same end differ:
 * - the view asks for play twice, and loads a refused track twice: once here;
 * - a refused play is known only after the call, so what is done about it comes after the next song
 *   is queued and the session handed over: always so here;
 * - the reverb is sent with every change of the sound: here when it changes;
 * - the same position kept twice in a row (an end, a quit): once here.
 * - the view hands over a session of no song (Next from the media keys with an empty player and the
 *   song on repeat), which the core refuses: the port has none.
 * Tokens are numbered in the order the record meets them.
 */
import { clock, fresh, passTo, texts } from './playback/env';
import { App } from './playback/App';
import { boot, player } from './playback/app/bootstrap';
import { answerWith } from './playback/ipc';
import { explainSong, loadShuffleData, NO_STEERING, reorderRemaining, smartShuffleData, steer, steeringStore } from './playback/other/smartShuffle';
import type { SteeringAction } from './playback/other/smartShuffle';
import { songSoundStore, switchSongSound } from './playback/other/songSound';
import { setSound, versionStore } from './playback/other/soundEffects';
import { runEffects } from './playback/react';
import { open, speedChanged, store } from './playback/store';
import { tell } from './playback/tauriEvent';
import storage from './playback/utils/localStorage';

// mulberry32: only generates the inputs.
const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261222);
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];
const chance = (p: number) => prng() < p;

let draws: number[] = [];
const shuffleDraws = makePrng(7);
Math.random = () => {
  const value = shuffleDraws();
  draws.push(value);
  return value;
};

const SONGS = 'a b c d e f g:2 h:v7'.split(' ');
const someSongs = () => SONGS.filter(() => chance(0.6));
const aSound = () => ({
  semitones: pick([-4, -2, 0, 0, 2, 3.5]),
  keepPitch: chance(0.3),
  reverb: pick([0, 0, 0.35, 1]),
  size: pick(['room', 'hall', 'vast'] as const)
});
const versionOf = (id: string) => (id.includes(':v') ? { id: 7, songId: 'h', name: 'My mix', ...aSound() } : null);
/** The length is missing sometimes, as of a file whose tags do not say it. */
const songData = (id: string) => ({
  songId: id,
  title: chance(0.9) ? `Song ${id}` : '',
  path: `nemora://songs/${id.replace(':', '-')}.mp3`,
  duration: chance(0.85) ? 200 : 0,
  isAFavorite: chance(0.4),
  version: versionOf(id)
});
const fileData = () => ({
  ...songData(chance(0.5) ? 'file1' : pick(SONGS)),
  isKnownSource: chance(0.4),
  path: 'nemora://files/outside.mp3'
});
const smartData = () => ({ weights: Object.fromEntries(SONGS.map((id) => [id, pick([0.05, 0.4, 0.9, 1])])), pairFeedback: [] });

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Any = any;
const life = async () => {
  let engineCalls: Any[][] = [];
  let asks: unknown[][] = [];
  const ask = (...what: unknown[]) => {
    if (what[0] === 'session' && ['tell', 'repair'].includes(asks.at(-1)?.[0] as string)) asks.splice(-1, 0, what);
    else if (JSON.stringify(asks.at(-1)) !== JSON.stringify(what) || what[0] !== 'save') asks.push(what);
  };

  // ----- the library -----------------------------------------------------------------------------
  /** Questions not answered yet, in the order they were asked. */
  let waiting: { at: number; what: string; about: string; resolve: (v: unknown) => void; reject: (e: unknown) => void }[] = [];
  let asked = 0;
  const later = (what: string, about: string) => {
    ask(what, about);
    return new Promise((resolve, reject) => waiting.push({ at: asked++, what, about, resolve, reject }));
  };
  let smart = { hasInfluence: true, data: smartData() };
  let likes: 'change' | 'same' | 'fail' = 'change';
  let beforeQuit: () => Promise<void> = async () => undefined;
  const listens = new Proxy({}, { get: () => () => undefined });
  const openedWith = chance(0.15) ? fileData() : null;
  const api = {
    playerControls: {
      songPlaybackStateChange: (isPlaying: boolean) => ask('playing', isPlaying),
      // Answered at once: the view gives a late answer to whatever song is in the player by then, the
      // port to its own song only.
      toggleLikeSongs: async (songs: string[], isLiked: boolean) => {
        if (songs[0]) ask('like', songs[0], isLiked);
        if (likes === 'fail' || !songs[0]) throw new Error('gone');
        return { likes: likes === 'change' && isLiked ? songs : [], dislikes: likes === 'change' && !isLiked ? songs : [] };
      }
    },
    quitEvent: { beforeQuitEvent: (handler: () => Promise<void>) => (beforeQuit = handler) },
    windowControls: listens,
    fullscreen: listens,
    audioLibraryControls: {
      getSong: (id: string) => later('song', id),
      checkForStartUpSongs: async () => openedWith,
      recordPlaySession: async (session: { songId?: string }) => {
        if (session.songId) ask('session', structuredClone(session));
      }
    },
    songUpdates: { healSongForPlayback: (song?: string) => later('repair', song ?? '') },
    unknownSource: { getSongFromUnknownSource: (path: string) => later('file', path) },
    tierlistsData: {
      getTierlistData: async () => {
        ask('tierlists');
        return [{ influencesShuffle: smart.hasInfluence }];
      },
      getMegaShuffleData: async (_songs: string[], intensity: number, by: { options: object; steering?: object }) => {
        ask('smart', intensity, by.options, by.steering ?? null);
        return smart.data;
      },
      explainShuffle: async (songs: string[], intensity: number, options: object) => {
        ask('explain', songs, intensity, options);
        return {};
      },
      energyAnalysis: async () => ask('energy')
    }
  };
  texts.written = (key, text) => {
    if (key !== 'nemora.songSounds') ask('save', key, JSON.parse(text));
  };

  // ----- the engine ------------------------------------------------------------------------------
  let engine = { current: 0, queued: 0, loaded: false, asked: false, playing: false, sought: null as number | null, queuedLoaded: false };
  let refusesPlay = false;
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
    if (name === 'engine_play') {
      if (refusesPlay) throw new Error('no device');
      engine.asked = true;
    }
    if (name === 'engine_pause') engine.asked = false;
    if (name === 'engine_seek') engine.sought = call[1];
    if (name === 'engine_stop') engine = { ...engine, current: 0, queued: 0, loaded: false, asked: false, playing: false };
    return undefined;
  });

  /** Tokens as the record numbers them. */
  const tokens: number[] = [];
  const tokenOf = (token: number) => {
    if (token === 0) return 0;
    if (!tokens.includes(token)) tokens.push(token);
    return tokens.indexOf(token) + 1;
  };
  let reverb = '';
  const record = () => {
    const calls: Any[][] = [];
    for (const call of engineCalls) {
      const last = calls.at(-1);
      if (call[0] === 'play' && (last?.[0] === 'play' || (last?.[0] === 'load' && last[3]))) continue;
      if (call[0] === 'load' && last?.[0] === 'load' && last[2] === call[2]) calls.pop();
      if (call[0] === 'reverb') {
        if (reverb === String(call)) continue;
        reverb = String(call);
      }
      if (call[0] === 'queue_next' && last?.[0] === 'pause') calls.splice(-1, 0, call);
      else calls.push(call);
    }
    return calls.map((call) => (call[0] === 'load' || call[0] === 'queue_next' ? [call[0], tokenOf(call[1]), ...call.slice(2)] : call));
  };

  // ----- the start -------------------------------------------------------------------------------
  const queue = someSongs();
  const last = chance(0.7) ? pick(SONGS) : '';
  const isTierShuffling = chance(0.25);
  const isSteered = isTierShuffling && chance(0.7);
  const saved = {
    playback: {
      currentSong: { songId: last, stoppedPosition: pick([0, 40.5, 199]) },
      isRepeating: pick(['false', 'false', 'repeat', 'repeat-1']),
      isShuffling: !isTierShuffling && chance(0.3),
      isTierShuffling,
      volume: { isMuted: chance(0.1), value: pick([50, 100, 12]) },
      playbackRate: 1
    },
    queue: { currentSongIndex: chance(0.1) ? null : 0, queue, queueType: 'songs' }
  };
  const remembered = chance(0.6) ? JSON.stringify({ songId: chance(0.8) ? last : 'z', position: pick([0.5, 30.25, 198]) }) : null;
  const ownSound = chance(0.4) ? JSON.stringify({ ...aSound(), unit: 'st' }) : null;
  fresh(api, { 'nemora.resumePosition': remembered, 'nemora.sound': ownSound });
  open(saved);
  smartShuffleData.current = { weights: {}, pairFeedback: [] } as never;
  steeringStore.setState(() => NO_STEERING);
  // Forgets the reasons read in the life before.
  await loadShuffleData();
  asks = [];
  versionStore.setState(() => null);
  songSoundStore.setState(() => ({}));
  boot();
  player.addEventListener('player/trackchange', () => ask('song changed'));
  const app = App(
    (notices) => notices.forEach(({ id, content }) => ask('tell', id, content)),
    (_isVisible, prompt) => {
      const { type, props } = prompt as { type: string; props: { err?: unknown } };
      ask('unplayable', type === 'ErrorPrompt' ? null : String(props.err));
    }
  );
  runEffects();
  await passTo(clock.now);

  /** A part of the state is written down when it has changed. */
  const seen = new Map<string, string>();
  const look = () => {
    const { player: p, localStorage: l, currentSongData } = store.state;
    const result = {
      calls: record(),
      asks,
      draws,
      state: {
        song: currentSongData,
        playback: l.playback,
        queue: { at: l.queue.currentSongIndex, songs: l.queue.queue, before: l.queue.queueBeforeShuffle ?? [], id: l.queue.queueId ?? null },
        player: { playing: p.isCurrentSongPlaying, repeat: p.isRepeating, shuffle: p.isShuffling, smart: p.isTierShuffling, volume: p.volume, position: p.songPosition },
        sound: [player.varispeed, player.playbackRate],
        steering: steeringStore.state,
        media: {
          source: player.src,
          position: player.currentTime,
          duration: Number.isFinite(player.duration) ? player.duration : null,
          paused: player.paused,
          ended: player.ended,
          ready: player.readyState === 4
        }
      }
    };
    engineCalls = [];
    asks = [];
    draws = [];
    const { state, ...rest } = structuredClone(result);
    const parts = Object.entries(state).filter(([name, part]) => {
      const text = JSON.stringify(part);
      if (seen.get(name) === text) return false;
      seen.set(name, text);
      return true;
    });
    return { ...rest, state: Object.fromEntries(parts) };
  };
  const start = { now: clock.now, saved, remembered, sound: ownSound, openedWith: structuredClone(openedWith), smart: structuredClone(smart), after: look() };

  // ----- the steps -------------------------------------------------------------------------------
  const engineSays = (): unknown[] | null => {
    if (!engine.current) return null;
    const token = tokens.indexOf(engine.current) + 1;
    const say = (kind: string, more: object, of = engine.current) => {
      const event = { kind, token: of, ...more };
      tell(event);
      return ['engine', { ...event, token: tokens.indexOf(of) + 1 }];
    };
    if (!token) return null;
    if (!engine.loaded) {
      if (chance(0.2)) return say('error', { message: 'cannot open' });
      engine.loaded = true;
      return say('loaded', { duration: pick([200, 200, 61.5]) });
    }
    if (engine.sought !== null) {
      const position = engine.sought;
      engine.sought = null;
      return say('seeked', { position });
    }
    if (engine.asked !== engine.playing) {
      engine.playing = engine.asked;
      return say(engine.asked ? 'playing' : 'paused', { position: pick([0, 0.02, 12.25]) });
    }
    if (engine.queued && !engine.queuedLoaded && chance(0.5)) {
      engine.queuedLoaded = true;
      return say('loaded', { duration: pick([200, 150]) }, engine.queued);
    }
    if (!engine.playing || chance(0.5)) return say('position', { position: pick([0.5, 4, 12.25, 61, 190.125]) });
    const next = engine.queued && chance(0.9) ? engine.queued : null;
    const ended = engine.current;
    engine = next
      ? { ...engine, current: next, queued: 0, loaded: engine.queuedLoaded, queuedLoaded: false, sought: null }
      : { ...engine, playing: false, asked: false, queued: 0 };
    tell({ kind: 'ended', token: ended, next });
    return ['engine', { kind: 'ended', token: tokens.indexOf(ended) + 1, next: next ? tokens.indexOf(next) + 1 : null }];
  };

  const answers = () => {
    const index = chance(0.85) ? waiting.length - 1 : int(waiting.length);
    const [question] = waiting.splice(index, 1);
    let answer: unknown = null;
    const fails = chance(0.1);
    if (question.what === 'song') answer = chance(0.95) ? songData(question.about) : null;
    if (question.what === 'file') answer = fileData();
    if (question.what === 'repair') answer = chance(0.5);
    if (fails) question.reject('gone');
    else question.resolve(answer);
    return ['answer', question.at, fails ? { error: 'gone' } : { ok: answer }];
  };

  const aSteer = (): SteeringAction => {
    const songId = pick(SONGS);
    switch (int(9)) {
      case 0:
        return { kind: 'lessArtist', artist: pick(['Ado', 'ZUTOMAYO']) };
      case 1:
        return { kind: 'moreLike', songId, title: `Song ${songId}` };
      case 2:
      case 3:
        return { kind: 'notNow', songId, title: `Song ${songId}` };
      case 4:
        return { kind: 'filter', filter: pick(['onlyUnheard', 'onlyRanked', 'boostNew'] as const), isOn: chance(0.7) };
      case 5: {
        const what = pick(['lessArtists', 'moreLike', 'notNow'] as const);
        return { kind: 'remove', what, value: pick([...steeringStore.state[what], songId]) };
      }
      case 6: {
        const mode = pick(['comfort', 'discovery', 'rediscover', 'flow', undefined] as const);
        return mode ? { kind: 'mode', mode } : { kind: 'mode' };
      }
      case 7:
        if (chance(0.3)) return { kind: 'clear' };
        return chance(0.5) ? { kind: 'lens', lens: 't1', name: 'Tierlist' } : { kind: 'lens', songs: someSongs(), name: 'Island' };
      default:
        return chance(0.7) ? { kind: 'follow', on: true, name: `Song ${songId}` } : { kind: 'follow', on: false, ...(chance(0.5) ? { name: 'Nothing' } : {}) };
    }
  };
  const aPreference = () => {
    if (chance(0.2)) return ['tierShuffleIntensity', pick([0, 0.25, 0.6, 1])];
    const key = pick([
      'isSessionFiltersEnabled', 'isSessionFiltersEnabled', 'isSkipAwareDisabled', 'isListeningLearningDisabled',
      'isAdaptiveShuffleDisabled', 'isImplicitDuelsDisabled', 'isFreshnessByDaysDisabled', 'isFairRotationDisabled',
      'isForgottenFavouritesDisabled', 'isArtistFatigueEnabled', 'isNightShuffleEnabled', 'isFollowTasteMapEnabled',
      'isEnergyFlowEnabled'
    ] as const);
    return [key, chance(0.7)];
  };

  const userDoes = (): unknown[] | null => {
    const steers = prng() / (isSteered ? 5 : 1);
    if (steers < 0.1) {
      const act = aSteer();
      void steer(act);
      return ['steer', act];
    }
    if (steers < 0.14) {
      const [key, value] = aPreference();
      storage.preferences.setPreferences(key as never, value as never);
      if (store.state.player.isTierShuffling) void loadShuffleData().then(reorderRemaining);
      return ['smart setting', key, value];
    }
    if (steers < 0.15) {
      document.dispatchEvent(Object.assign(new Event('app/dataUpdates'), { detail: [{ dataType: 'eloDuels' }] }));
      return ['duel'];
    }
    // With no song in the player the view marks nothing as a favourite.
    if (steers >= 0.96 && store.state.currentSongData.songId) {
      likes = pick(['change', 'change', 'same', 'fail'] as const);
      const op = ['like', chance(0.4) ? null : chance(0.5), chance(0.3), likes];
      app.toggleIsFavorite((op[1] as boolean | null) ?? undefined, op[2] as boolean);
      return op;
    }
    if (steers < 0.18) {
      const songs = someSongs();
      songs.forEach((id) => void explainSong(id));
      return ['explain', songs];
    }
    const { queue: songs, queueBeforeShuffle: before, currentSongIndex: at } = store.state.localStorage.queue;
    const isRestorable = !before?.length || before.length === songs.length;
    const roll = int(100);
    if (roll < 18) {
      const target = chance(0.4) ? int(songs.length + 1) : null;
      const op = ['play', target !== null && songs[target] ? songs[target] : pick(SONGS), chance(0.2), target];
      app.playSong(op[1] as string, true, op[2] as boolean, target ?? undefined);
      return op;
    }
    if (roll < 28) {
      const force = chance(0.8) ? null : chance(0.5);
      app.toggleSongPlayback(force ?? undefined);
      return ['toggle', force];
    }
    if (roll < 34) {
      app.handleSkipBackwardClick();
      return ['back'];
    }
    if (roll < 48) {
      const by = chance(0.7) ? 'USER_SKIP' : 'PLAYER_SKIP';
      app.handleSkipForwardClick(by);
      return ['next', by];
    }
    if (roll < 54) {
      const to = pick([0, 0.5, 10, 33.3, 150, 500, -4]);
      app.updateSongPosition(to);
      return ['seek', to];
    }
    if (roll < 57) {
      const to = int(songs.length + 1);
      app.changeQueueCurrentSongIndex(to);
      return ['goto', to];
    }
    if (roll < 62) {
      const op = ['create', someSongs(), chance(0.5) ? 'p1' : null, chance(0.5) ? null : chance(0.5), chance(0.6)];
      app.createQueue([...(op[1] as string[])], 'playlist', (op[3] as boolean | null) ?? undefined, (op[2] as string | null) ?? undefined, op[4] as boolean);
      return op;
    }
    if (roll < 67) {
      const current = chance(0.5) ? 'same' : int(songs.length + 1);
      const restore = isRestorable && at !== null && at < songs.length && chance(0.4);
      const added = chance(0.5) && !restore ? [...songs, pick(SONGS)] : null;
      const op = ['update', current, added, chance(0.4), chance(0.7), restore];
      app.updateQueueData(current === 'same' ? undefined : (current as number), added ? [...added] : undefined, op[3] as boolean, op[4] as boolean, restore);
      return op;
    }
    // Putting back an order the queue has outgrown leaves the view at place -1: the queue's oracle
    // says more. The port has no such place.
    if (roll < 73 && isRestorable) {
      const on = chance(0.7) ? null : chance(0.5);
      smart = { hasInfluence: chance(0.85), data: smartData() };
      app.toggleTierShuffle(on ?? undefined);
      return ['smart', on, structuredClone(smart)];
    }
    if (roll >= 73 && roll < 78) {
      const to = chance(0.7) ? null : pick(['false', 'repeat', 'repeat-1']);
      app.toggleRepeat((to ?? undefined) as never);
      return ['repeat', to];
    }
    if (roll < 81) {
      const to = pick([0, 30, 75]);
      app.updateVolume(to);
      return ['volume', to];
    }
    if (roll < 83) {
      const off = chance(0.5);
      app.toggleMutedState(off);
      return ['mute', off];
    }
    if (roll < 84) {
      const gains = Object.fromEntries(Object.keys(store.state.localStorage.equalizerPreset).map((band) => [band, int(9) - 4]));
      app.updateEqualizerOptions(gains as never);
      return ['equalizer', Object.values(gains)];
    }
    if (roll < 87) {
      const change = aSound();
      setSound(change);
      return ['sound', change];
    }
    if (roll < 90) {
      const op = ['switch', pick(SONGS.slice(0, 7)), chance(0.7) ? aSound() : null];
      switchSongSound(op[1] as string, op[2] as never);
      return op;
    }
    if (roll < 91 && !versionStore.state) {
      const to = 0.5 + prng();
      storage.setItem('playback', 'playbackRate', to);
      speedChanged();
      return ['rate', to];
    }
    if (roll < 93) {
      const op = ['file', fileData(), chance(0.8)];
      app.playSongFromUnknownSource(structuredClone(op[1]) as never, op[2] as boolean);
      return op;
    }
    if (roll < 95) {
      app.fetchSongFromUnknownSource('C:/outside.mp3');
      return ['open', 'C:/outside.mp3'];
    }
    if (roll < 96) {
      app.clearAudioPlayerData();
      return ['delete'];
    }
    if (roll < 98) {
      refusesPlay = !refusesPlay;
      return ['refuse play', refusesPlay];
    }
    const data = { ...store.state.currentSongData, title: 'Edited' };
    app.updateCurrentSongData(() => structuredClone(data));
    return ['edit', data];
  };

  const steps: unknown[] = [];
  const isBusy = chance(0.3);
  for (let i = 0; i < 70; i += 1) {
    let op: unknown[] | null = null;
    let until = clock.now;
    const roll = prng();
    if (waiting.length > 0 && roll < 0.35) op = answers();
    else if (roll < (isBusy ? 0.6 : 0.8)) op = engineSays();
    else if (roll < 0.9) op = userDoes();
    if (!op) {
      op = ['wait', pick([1, 40, 250, 1000, 1500, 2000, 4000, 11000])];
      until += op[1] as number;
    }
    // Reasons asked for are waited for: when the weights change in between, the view forgets that it
    // has asked and asks again.
    if (op[0] === 'explain') until += 30;
    await passTo(until);
    steps.push({ op: structuredClone(op), ...look() });
  }
  await beforeQuit();
  window.dispatchEvent(new Event('pagehide'));
  await passTo(clock.now);
  steps.push({ op: ['quit'], ...look() });
  return { start, steps };
};

const main = async () => {
  const lives = [];
  for (let i = 0; i < 120; i += 1) {
    lives.push(await life());
    // The view remembers for good when it last wrote the position: long ago, for the next life.
    clock.now += 10_000;
  }
  process.stdout.write(JSON.stringify(lives));
};
void main().catch((e) => process.stderr.write(String(e.stack)));
