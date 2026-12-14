/*
 * Oracle: the web view's state reducer (3.0.5, `other/appReducer.tsx`, copied unchanged into
 * tools/oracle/app-reducer/) on random sequences of the actions that change the application model,
 * for the Rust port (crates/nemora-app/tests/model_oracle.rs). Regenerate with
 * `tools/oracle/run.ps1 -Name app-reducer -Old E:\NemoraReborn\apps\desktop`.
 *
 * The model is the part of the reducer's state the native build keeps outside its view: the theme,
 * the user data, the player, the playing song, the saved slices and the battery. Each case starts
 * from the reducer's initial state over a saved store, applies its actions one by one and records
 * the model after each as the FNV-1a 64 hash of its JSON text in UTF-8 (`null` where the reducer
 * throws, the state then unchanged), the last model's whole text, and the calls the reducer makes
 * to the shell (`changePlayerType`). The hashes keep the comparison exact at a tenth of the size.
 *
 * Action data takes the shapes the view dispatches, and also `undefined` and `null`, which the
 * reducer's `??` treats alike and its `typeof x === 'object'` does not (a `null` for the preferences
 * takes their place). `UPDATE_LOCAL_STORAGE` always gets an object: a `null` there would take the
 * whole store's place, which no caller does and no later action survives.
 */
import { USER_DATA_TEMPLATE, reducer } from './app-reducer/appReducer';
import { LOCAL_STORAGE_DEFAULT_TEMPLATE } from './view-state/template';

const effects: string[] = [];
(globalThis as Record<string, unknown>).window = {
  api: { windowControls: { changePlayerType: (type: unknown) => effects.push(`changePlayerType ${JSON.stringify(type)}`) } }
};

// mulberry32: only generates the inputs.
const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261216);
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];
const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

const UNDEFINED = Symbol('undefined');
const maybe = <T>(value: () => T): T | null | typeof UNDEFINED => {
  const r = prng();
  return r < 0.12 ? UNDEFINED : r < 0.24 ? null : value();
};
const bool = () => prng() < 0.5;
const SONG_IDS = ['gcayngw7bn45gb5pgu645fa2yu', 'h2tdupzprasktkdrbspnj3e2rm', 's5hiaudoel4xyupwcbvqzezc54', 'x'];

const song = () => {
  const data: Record<string, unknown> = { title: pick(['Glow', 'Звезда', '残酷な天使のテーゼ']), duration: int(400) };
  if (prng() < 0.8) data.songId = prng() < 0.1 ? null : pick(SONG_IDS);
  if (prng() < 0.5) data.isAFavorite = bool();
  return data;
};
const queue = () => {
  const data: Record<string, unknown> = {
    currentSongIndex: prng() < 0.2 ? null : int(5),
    queue: Array.from({ length: int(5) }, () => pick(SONG_IDS)),
    queueType: pick(['songs', 'playlist', 'album'])
  };
  if (prng() < 0.3) data.queueId = pick(['p1', 'Favorites']);
  if (prng() < 0.2) data.queueBeforeShuffle = [2, 0, 1];
  return data;
};
const storage = () => {
  const data = clone(LOCAL_STORAGE_DEFAULT_TEMPLATE) as unknown as Record<string, Record<string, unknown>>;
  data.playback.isRepeating = pick(['false', 'repeat', 'repeat-1']);
  data.playback.isShuffling = bool();
  data.playback.isTierShuffling = bool();
  data.playback.volume = { isMuted: bool(), value: int(101) };
  data.playback.playbackRate = pick([1, 1.25, 0.75]);
  data.preferences.isReducedMotion = bool();
  if (prng() < 0.3) delete data.preferences.showSongRemainingTime;
  if (prng() < 0.3) data.preferences.extra = 'kept';
  return data;
};
const userData = () => {
  const data = clone(USER_DATA_TEMPLATE) as unknown as Record<string, unknown>;
  data.language = pick(['en', 'ru', 'system']);
  data.theme = { isDarkMode: bool(), useSystemTheme: bool() };
  if (prng() < 0.3) data.recentSearches = ['mgmt'];
  return data;
};

const ACTIONS: [string, () => unknown][] = [
  ['USER_DATA_CHANGE', () => maybe(userData)],
  ['APP_THEME_CHANGE', () => maybe(() => ({ isDarkMode: bool(), useSystemTheme: bool() }))],
  ['TOGGLE_REDUCED_MOTION', () => maybe(bool)],
  ['TOGGLE_SONG_INDEXING', () => maybe(bool)],
  ['TOGGLE_SHOW_SONG_REMAINING_DURATION', () => maybe(bool)],
  ['CURRENT_SONG_DATA_CHANGE', () => (prng() < 0.08 ? pick([UNDEFINED, null]) : song())],
  ['UP_NEXT_SONG_DATA_CHANGE', () => maybe(song)],
  ['CURRENT_SONG_PLAYBACK_STATE', () => maybe(bool)],
  ['UPDATE_PLAYER_TYPE', () => maybe(() => pick(['normal', 'mini', 'full']))],
  ['UPDATE_SONG_POSITION', () => maybe(() => pick([0, int(300), prng() * 300]))],
  ['UPDATE_IS_REPEATING_STATE', () => maybe(() => pick(['false', 'repeat', 'repeat-1']))],
  ['TOGGLE_IS_FAVORITE_STATE', () => maybe(bool)],
  ['TOGGLE_SHUFFLE_STATE', () => maybe(bool)],
  ['TOGGLE_TIER_SHUFFLE_STATE', () => maybe(bool)],
  ['UPDATE_VOLUME', () => maybe(() => ({ isMuted: bool(), value: int(101) }))],
  ['UPDATE_VOLUME_VALUE', () => maybe(() => pick([0, int(101), 37.5]))],
  ['UPDATE_MUTED_STATE', () => maybe(bool)],
  ['UPDATE_QUEUE', () => maybe(queue)],
  ['PLAYER_WAITING_STATUS', () => maybe(bool)],
  ['UPDATE_LOCAL_STORAGE', () => (prng() < 0.15 ? UNDEFINED : storage())],
  ['UPDATE_LOCAL_STORAGE_PREFERENCES', () => (prng() < 0.15 ? pick([UNDEFINED, null]) : storage().preferences)],
  ['UPDATE_BATTERY_POWER_STATE', () => maybe(bool)],
  // Actions the type lists and the reducer has no case for.
  ['START_PLAY_STATE_CHANGE', () => maybe(bool)],
  ['UPDATE_QUEUE_CURRENT_SONG_INDEX', () => maybe(() => int(5))]
];

/** `DEFAULT_REDUCER_DATA` of appReducer.tsx over a saved store, the view parts left as they start. */
const initial = (localStorage: Record<string, Record<string, unknown>>) => {
  const playback = localStorage.playback as Record<string, unknown>;
  return {
    isDarkMode: false,
    playerType: 'normal',
    player: {
      isCurrentSongPlaying: false,
      volume: playback.volume,
      isRepeating: playback.isRepeating,
      isShuffling: playback.isShuffling,
      isTierShuffling: false,
      songPosition: 0,
      isPlayerStalled: false,
      playbackRate: playback.playbackRate
    },
    userData: USER_DATA_TEMPLATE,
    currentSongData: {},
    upNextSongData: {},
    localStorage,
    navigationHistory: { pageHistoryIndex: 0, history: [{ pageTitle: 'Home', data: undefined }] },
    currentlyActivePage: { pageTitle: 'Home', data: undefined },
    contextMenuData: { isVisible: false, menuItems: [], pageX: 200, pageY: 200 },
    notificationPanelData: { notifications: [] },
    promptMenuNavigationData: { isVisible: false, prompts: [], currentActiveIndex: 0 },
    promptMenuData: { isVisible: false, prompt: undefined, className: undefined, currentActiveIndex: 0, noOfPrompts: 0 },
    multipleSelectionsData: { isEnabled: false, multipleSelections: [] },
    isOnBatteryPower: false
  };
};

type State = ReturnType<typeof initial>;

const fnv1a64 = (text: string) => {
  let hash = 0xcbf29ce484222325n;
  for (const byte of Buffer.from(text, 'utf8')) hash = BigInt.asUintN(64, (hash ^ BigInt(byte)) * 0x100000001b3n);
  return hash.toString(16).padStart(16, '0');
};
const model = (state: State) =>
  JSON.stringify({
    isDarkMode: state.isDarkMode,
    playerType: state.playerType,
    player: state.player,
    userData: state.userData,
    currentSongData: state.currentSongData,
    localStorage: state.localStorage,
    isOnBatteryPower: state.isOnBatteryPower
  });

const cases = [];
for (let c = 0; c < 400; c += 1) {
  const localStorage = storage();
  let state = initial(clone(localStorage)) as State;
  const actions: { type: string; data?: unknown }[] = [];
  const states: (string | null)[] = [];
  effects.length = 0;
  for (let i = 1 + int(25); i > 0; i -= 1) {
    const [type, make] = pick(ACTIONS);
    const data = make();
    const action = data === UNDEFINED ? { type } : { type, data };
    actions.push(clone(action));
    try {
      state = reducer(state as never, action as never) as unknown as State;
      states.push(fnv1a64(model(state)));
    } catch {
      states.push(null);
    }
  }
  cases.push({ localStorage, actions, states, last: model(state), effects: [...effects] });
}

process.stdout.write(JSON.stringify({ initial: model(initial(clone(LOCAL_STORAGE_DEFAULT_TEMPLATE) as never)), cases }));
