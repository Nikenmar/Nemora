// Stands in for `store.ts`: the view's reducer over a plain store.
//
// The sound's own subscriber takes the view's change of the speed setting for the user's, so a
// version with Keep pitch counts as changed as soon as it plays (tools/oracle/sound/store.ts says
// more). Here it hears only of a change from outside (`speedChanged`).
import { LOCAL_STORAGE_DEFAULT_TEMPLATE, USER_DATA_TEMPLATE, reducer } from './other/appReducer';

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type State = any;
const followers = new Set<() => void>();
let sound: (() => void)[] = [];
export const store = {
  isForSound: false,
  state: {} as State,
  setState(change: (state: State) => State) {
    store.state = change(store.state);
    for (const follower of [...followers]) follower();
  },
  subscribe(callback: () => void) {
    if (store.isForSound) {
      sound.push(callback);
      return () => undefined;
    }
    followers.add(callback);
    return () => followers.delete(callback);
  }
};
export const dispatch = (action: never) => store.setState((state) => reducer(state, action));

/** `DEFAULT_REDUCER_DATA` over what was saved, as far as playback reads it. */
export const open = (saved: Record<string, unknown>) => {
  const localStorage = { ...structuredClone(LOCAL_STORAGE_DEFAULT_TEMPLATE), ...structuredClone(saved) } as State;
  const { playback } = localStorage;
  followers.clear();
  sound = [];
  store.state = {
    isDarkMode: false,
    playerType: 'normal',
    player: {
      isCurrentSongPlaying: false,
      volume: { ...playback.volume },
      isRepeating: playback.isRepeating,
      isShuffling: playback.isShuffling,
      isTierShuffling: false,
      songPosition: 0,
      isPlayerStalled: false,
      playbackRate: playback.playbackRate
    },
    userData: USER_DATA_TEMPLATE,
    currentSongData: {},
    localStorage,
    navigationHistory: { history: [] },
    isOnBatteryPower: false
  };
};
export const speedChanged = () => {
  for (const callback of sound) callback();
};
