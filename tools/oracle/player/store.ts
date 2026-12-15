// Stands in for the view's store: only what the player reads, changed by the oracle.
const subscribers = new Set<() => void>();
export const store = {
  state: {
    localStorage: {
      queue: { queue: [] as string[], currentSongIndex: null as number | null },
      equalizerPreset: {} as Record<string, number>,
      playback: { playbackRate: 1 }
    },
    player: { volume: { value: 100, isMuted: false }, isRepeating: 'false', playbackRate: 1 },
    currentSongData: { songId: '' }
  },
  subscribe(callback: () => void) {
    subscribers.add(callback);
    return () => subscribers.delete(callback);
  }
};
export const changed = () => {
  for (const callback of subscribers) callback();
};
