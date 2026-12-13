/**
 * Monotonic intent owner for playback selection (S1).
 *
 * Every explicit track selection, file open, or player reset advances the token. Async callers
 * capture their token before the first await and check `isCurrent(token)` before applying any
 * side effect (store, player, queue, listening session, palette, or error prompt).
 */
export interface PlaybackIntent {
  begin(): number;
  current(): number;
  isCurrent(token: number): boolean;
  invalidate(): number;
  onInvalidate(listener: () => void): () => void;
}

export function createPlaybackIntent(): PlaybackIntent {
  let token = 0;
  const listeners = new Set<() => void>();

  const bump = (): number => {
    token += 1;
    for (const listener of listeners) listener();
    return token;
  };

  return {
    begin: bump,
    current: () => token,
    isCurrent: (candidate: number) => candidate === token,
    invalidate: bump,
    onInvalidate(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    }
  };
}
