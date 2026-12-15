// Stands in for the view's store and window: what the sound reads.
//
// The view tells its subscribers of every change, its own change of the speed setting too, and takes
// that for the old speed setting being moved: a version with Keep pitch counts as changed as soon as
// it plays, and loses a name of its own in the tag. The port does not do that, so here only a change
// from outside is told.
type CurrentSong = { songId?: string; version?: unknown };
const kept = new Map<string, string>();
(globalThis as Record<string, unknown>).localStorage = {
  getItem: (key: string) => kept.get(key) ?? null,
  setItem: (key: string, value: string) => void kept.set(key, value),
  clear: () => kept.clear()
};

let subscribers: (() => void)[] = [];
export const store = {
  state: {
    localStorage: { playback: { playbackRate: 1 }, preferences: {} as Record<string, unknown> },
    currentSongData: {} as CurrentSong
  },
  subscribe(callback: () => void) {
    subscribers.push(callback);
    return () => undefined;
  },
  forget() {
    subscribers = [];
  }
};

/** The speed setting is changed on the settings page. */
export const speedChanged = (rate: number) => {
  store.state.localStorage.playback.playbackRate = rate;
  for (const callback of subscribers) callback();
};
