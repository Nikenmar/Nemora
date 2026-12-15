// Stands in for the view's store: what the queue's operations read, and the two actions they send
// (the reducer itself is the app-reducer oracle's).
type Queue = {
  queue: (string | undefined)[];
  currentSongIndex: number | null;
  queueType?: string;
  queueId?: string;
  queueBeforeShuffle?: number[];
};
export const store = {
  state: {
    localStorage: {
      queue: { queue: [], currentSongIndex: null } as Queue,
      preferences: {} as Record<string, unknown>,
      playback: { playbackRate: 1 }
    },
    player: { isShuffling: false, isTierShuffling: false }
  }
};
export const dispatch = ({ type, data }: { type: string; data?: boolean }) => {
  const { player } = store.state;
  if (type === 'TOGGLE_SHUFFLE_STATE') player.isShuffling = data ?? !player.isShuffling;
  else if (type === 'TOGGLE_TIER_SHUFFLE_STATE') player.isTierShuffling = data ?? !player.isTierShuffling;
  else throw new Error(type);
};
