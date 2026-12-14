import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const ipcMock = vi.fn();
vi.mock('@platform/ipc', () => ({
  ipc: (...args: unknown[]) => ipcMock(...args)
}));

import { store } from '@renderer/store';
import {
  LAST_WRITE_SLICE,
  SLICES,
  canonical,
  compareSlices,
  flushPersistShadow,
  isCoreNewer,
  isSameQueueComposition,
  localKeysToRestore,
  resetPersistShadowForTest,
  slicesToRestore,
  snapshotQueueComposition,
  withLastWrite,
  writeNow
} from '@renderer/other/persistShadow';

/** PLAN/21 P21.4: the shadow read's comparison of the core's copy with the view's blob. */
const blob = () =>
  ({
    preferences: { b: 1, a: [1, 2, { y: 2, x: 1 }] },
    playback: { currentSong: { songId: 's2', stoppedPosition: 12.5 } },
    queue: { currentSongIndex: 1, queue: ['s1', 's2:3', 's3'], queueType: 'songs' },
    ignoredSeparateArtists: [],
    ignoredSongsWithFeatArtists: [],
    ignoredDuplicates: { albums: [], artists: [], genres: [] },
    sortingStates: {},
    equalizerPreset: { thirtyTwoHertzFilter: 0 },
    lyricsEditorSettings: { offset: 0 },
    duels: { history: [] }
  }) as unknown as LocalStorage;

const coreOf = (b: LocalStorage) => ({
  ...Object.fromEntries(SLICES.map((s) => [s, JSON.parse(JSON.stringify(b[s]))])),
  coreQueue: { songIds: ['s1', 's2', 's3'], index: 1, positionMs: 12500 }
});

describe('persist shadow', () => {
  it('keys in any order are the same JSON', () => {
    expect(canonical({ b: 1, a: { d: 1, c: [{ z: 1, y: 2 }] } })).toBe(canonical({ a: { c: [{ y: 2, z: 1 }], d: 1 }, b: 1 }));
    expect(canonical([1, 2])).not.toBe(canonical([2, 1]));
  });

  it('a core copy equal to the blob shows nothing', () => {
    const b = blob();
    expect(compareSlices(b, coreOf(b))).toEqual([]);
  });

  it('every differing or missing slice is named', () => {
    const b = blob();
    const core = coreOf(b) as Record<string, unknown>;
    (core.preferences as Record<string, unknown>).b = 2;
    delete core.duels;
    core.coreQueue = { songIds: ['s1', 's3'], index: 1, positionMs: 0 };
    const found = compareSlices(b, core).map((d) => d.slice);
    expect(found).toEqual(['preferences', 'duels', 'queue_items']);
  });

  it('restores from the core only what the blob does not have', () => {
    const b = blob();
    const core = coreOf(b) as Record<string, unknown>;
    (core.preferences as Record<string, unknown>).b = 99;
    // The blob is there: its slices stay, even where the core differs (the core's is the older).
    expect(slicesToRestore(JSON.stringify(b), core)).toEqual({});
    // A slice the blob lacks comes from the core.
    const partial = { ...b } as Record<string, unknown>;
    delete partial.duels;
    expect(Object.keys(slicesToRestore(JSON.stringify(partial), core))).toEqual(['duels']);
    // No blob at all (the webview's storage cleared): every slice the core has.
    expect(Object.keys(slicesToRestore(null, core)).sort()).toEqual([...SLICES].sort());
    // An unreadable blob counts as none.
    expect(Object.keys(slicesToRestore('{oops', core)).length).toBe(SLICES.length);
  });

  it('takes everything from a core the native build wrote since, and the view\'s own keys by the same rule', () => {
    expect([isCoreNewer(undefined), isCoreNewer(null), isCoreNewer('web'), isCoreNewer('native')]).toEqual([
      false,
      false,
      false,
      true
    ]);
    const b = blob();
    const core = coreOf(b) as Record<string, unknown>;
    (core.preferences as Record<string, unknown>).b = 99;
    delete core.duels;
    // Newer: every slice the core has, the blob's own where the core has none.
    const newer = slicesToRestore(JSON.stringify(b), core, true) as Record<string, unknown>;
    expect(Object.keys(newer).sort()).toEqual(SLICES.filter((s) => s !== 'duels').sort());
    expect((newer.preferences as Record<string, unknown>).b).toBe(99);

    const coreLocal = { 'nemora.sound': '{"semitones":-2}', 'nemora.resumePosition': '{"songId":"s1","position":4}' };
    const has = (key: string) => (key === 'nemora.sound' ? '{"semitones":0}' : null);
    // Not newer: only what the view lacks.
    expect(localKeysToRestore(coreLocal, false, has)).toEqual({ 'nemora.resumePosition': coreLocal['nemora.resumePosition'] });
    // Newer: all the core has; a key it lacks stays as the view has it.
    expect(localKeysToRestore(coreLocal, true, has)).toEqual(coreLocal);
    expect(localKeysToRestore(undefined, true, has)).toEqual({});
  });

  it('says when the core was last written, only beside a difference', () => {
    expect(withLastWrite([], 1_700_000_000_000)).toEqual([]);
    const difference = { slice: 'queue', detail: 'x' };
    expect(withLastWrite([difference], 1_700_000_000_000)).toEqual([
      difference,
      { slice: LAST_WRITE_SLICE, detail: '2023-11-14T22:13:20.000Z' }
    ]);
    expect(withLastWrite([difference], null)[1].detail).toBe('not recorded');
  });
});

describe('Q1: split queue composition vs position persistence', () => {
  const setStoreQueueAndPlayback = (queue: Queue, stoppedPosition: number, songId?: string) => {
    store.setState((state) => ({
      ...state,
      localStorage: {
        ...state.localStorage,
        queue,
        playback: {
          ...state.localStorage.playback,
          currentSong: {
            songId: songId ?? queue.queue[queue.currentSongIndex ?? 0] ?? '',
            stoppedPosition
          }
        }
      }
    }));
  };

  beforeEach(() => {
    ipcMock.mockReset();
    resetPersistShadowForTest();
    (window as unknown as { api: unknown }).api = {
      properties: { isInDevelopment: false }
    };
  });

  afterEach(() => {
    resetPersistShadowForTest();
    vi.restoreAllMocks();
  });

  it('sends compact position checkpoints without ID array on Next and seek/pause, and full writes on composition changes', async () => {
    let revCounter = 0;
    ipcMock.mockImplementation(async (cmd: string) => {
      if (cmd === 'persist_queue_full') {
        revCounter += 1;
        return { queueRev: `rev-${revCounter}` };
      }
      if (cmd === 'persist_queue_position') {
        return { ok: true, needsFull: false, queueRev: `rev-${revCounter}` };
      }
      return undefined;
    });

    const ids = Array.from({ length: 50 }, (_, i) => `song-${i}`);
    setStoreQueueAndPlayback({ currentSongIndex: 0, queue: ids, queueType: 'songs' }, 0.0, 'song-0');
    await writeNow();
    expect(ipcMock).toHaveBeenCalledTimes(1);
    expect(ipcMock.mock.calls[0][0]).toBe('persist_queue_full');

    // Next -> index 1, then Next -> index 2: compact checkpoints ONLY, zero ID array sent!
    ipcMock.mockClear();
    setStoreQueueAndPlayback({ currentSongIndex: 1, queue: [...ids], queueType: 'songs' }, 1.25, 'song-1');
    await writeNow();
    setStoreQueueAndPlayback({ currentSongIndex: 2, queue: [...ids], queueType: 'songs' }, 5.5, 'song-2');
    await writeNow();

    expect(ipcMock).toHaveBeenCalledTimes(2);
    expect(ipcMock.mock.calls[0][0]).toBe('persist_queue_position');
    expect(ipcMock.mock.calls[0][1].checkpoint.queueRev).toBe('rev-1');
    expect(ipcMock.mock.calls[0][1].checkpoint.currentSongIndex).toBe(1);
    expect(ipcMock.mock.calls[0][1].checkpoint.currentSongId).toBe('song-1');
    expect(ipcMock.mock.calls[1][0]).toBe('persist_queue_position');
    expect(ipcMock.mock.calls[1][1].checkpoint.currentSongIndex).toBe(2);
    expect(JSON.stringify(ipcMock.mock.calls[1][1])).not.toContain('song-49');

    // Seek / pause at the same index 2: compact checkpoint updates playback only, no full write.
    ipcMock.mockClear();
    setStoreQueueAndPlayback({ currentSongIndex: 2, queue: [...ids], queueType: 'songs' }, 33.75, 'song-2');
    await writeNow();
    expect(ipcMock).toHaveBeenCalledTimes(1);
    expect(ipcMock.mock.calls[0][0]).toBe('persist_queue_position');
    expect(ipcMock.mock.calls[0][1].checkpoint.currentSongIndex).toBe(2);
    expect(ipcMock.mock.calls[0][1].checkpoint.playback).toContain('33.75');

    // Composition changes: reorder same length, shuffle, source change, unknown field, clear -> ALL trigger full write!
    const reordered = [...ids];
    [reordered[0], reordered[1]] = [reordered[1], reordered[0]];
    const mutations: Queue[] = [
      { currentSongIndex: 2, queue: reordered, queueType: 'songs' },
      { currentSongIndex: 2, queue: reordered, queueType: 'songs', queueBeforeShuffle: [1, 0] },
      { currentSongIndex: 2, queue: reordered, queueType: 'playlist', queueId: 'pl-1', queueBeforeShuffle: [1, 0] },
      {
        ...({ currentSongIndex: 2, queue: reordered, queueType: 'playlist', queueId: 'pl-1', queueBeforeShuffle: [1, 0], customFlag: true } as unknown as Queue)
      },
      { currentSongIndex: null, queue: [], queueType: 'songs' }
    ];
    for (const nextQ of mutations) {
      ipcMock.mockClear();
      setStoreQueueAndPlayback(nextQ, 0, '');
      await writeNow();
      expect(ipcMock).toHaveBeenCalledTimes(1);
      expect(ipcMock.mock.calls[0][0]).toBe('persist_queue_full');
    }
  });

  it('serializes in-flight writes, collapses intermediate positions, recovers from needsFull and failure without losing new snapshots', async () => {
    let resolveFirstFull!: (v: { queueRev: string }) => void;
    let fullCalls = 0;
    let positionCalls = 0;

    ipcMock.mockImplementation((cmd: string) => {
      if (cmd === 'persist_queue_full') {
        fullCalls += 1;
        if (fullCalls === 1) {
          return new Promise<{ queueRev: string }>((resolve) => {
            resolveFirstFull = resolve;
          });
        }
        return Promise.resolve({ queueRev: `rev-${fullCalls}` });
      }
      if (cmd === 'persist_queue_position') {
        positionCalls += 1;
        // First checkpoint returns needsFull -> must auto-fallback to full write!
        if (positionCalls === 1) {
          return Promise.resolve({ ok: false, needsFull: true, queueRev: null });
        }
        return Promise.resolve({ ok: true, needsFull: false, queueRev: `rev-${fullCalls}` });
      }
      return Promise.resolve(undefined);
    });

    const ids = ['a', 'b', 'c', 'd'];
    setStoreQueueAndPlayback({ currentSongIndex: 0, queue: ids, queueType: 'songs' }, 0, 'a');
    const p1 = writeNow();
    expect(fullCalls).toBe(1);

    // While first full write is still in flight, user presses Next twice (0 -> 1 -> 2).
    setStoreQueueAndPlayback({ currentSongIndex: 1, queue: [...ids], queueType: 'songs' }, 2, 'b');
    void writeNow();
    setStoreQueueAndPlayback({ currentSongIndex: 2, queue: [...ids], queueType: 'songs' }, 4, 'c');
    void writeNow();
    // Strictly 1 in-flight write until the first completes!
    expect(fullCalls).toBe(1);
    expect(positionCalls).toBe(0);

    resolveFirstFull({ queueRev: 'rev-1' });
    await p1;

    // Only ONE position checkpoint (for the latest index 2) was sent, got needsFull, and triggered 1 fallback full write!
    expect(positionCalls).toBe(1);
    expect(fullCalls).toBe(2);

    // Next position checkpoint now uses rev-2 and succeeds cleanly.
    setStoreQueueAndPlayback({ currentSongIndex: 3, queue: [...ids], queueType: 'songs' }, 9, 'd');
    await writeNow();
    expect(positionCalls).toBe(2);
    expect(fullCalls).toBe(2);

    // Failed write on Q1 while Q2 arrives must NOT lose Q2 and must retry Q2!
    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    let rejectOld!: (err: Error) => void;
    ipcMock.mockReset();
    ipcMock
      .mockImplementationOnce(
        () =>
          new Promise((_, reject) => {
            rejectOld = reject;
          })
      )
      .mockResolvedValueOnce({ queueRev: 'rev-q2' });

    setStoreQueueAndPlayback({ currentSongIndex: 0, queue: ['q1'], queueType: 'songs' }, 0, 'q1');
    const pFail = writeNow();
    setStoreQueueAndPlayback({ currentSongIndex: 0, queue: ['q2'], queueType: 'songs' }, 0, 'q2');
    void writeNow();
    rejectOld(new Error('transient io error'));
    await pFail;

    expect(ipcMock).toHaveBeenCalledTimes(2);
    expect(ipcMock.mock.calls[1][0]).toBe('persist_queue_full');
    expect(ipcMock.mock.calls[1][1].slices.queue).toContain('q2');
    expect(warnSpy).toHaveBeenCalled();
  });

  it('writes the view\'s own keys with the slices, once each change', async () => {
    ipcMock.mockImplementation(async (cmd: string) => (cmd === 'persist_queue_full' ? { queueRev: 'rev-1' } : undefined));
    localStorage.setItem('nemora.sound', '{"semitones":-2}');
    localStorage.removeItem('nemora.correction');
    setStoreQueueAndPlayback({ currentSongIndex: 0, queue: ['a'], queueType: 'songs' }, 0, 'a');
    await writeNow();
    const first = ipcMock.mock.calls[0][1].slices as Record<string, string>;
    expect(first['nemora.sound']).toBe('{"semitones":-2}');
    expect('nemora.correction' in first).toBe(false);

    // Unchanged: nothing more to write.
    ipcMock.mockClear();
    await writeNow();
    expect(ipcMock).not.toHaveBeenCalled();

    // A key alone: a plain write of it.
    localStorage.setItem('nemora.resumePosition', '{"songId":"a","position":3}');
    await writeNow();
    expect(ipcMock).toHaveBeenCalledTimes(1);
    expect(ipcMock.mock.calls[0]).toEqual(['persist_write', { slices: { 'nemora.resumePosition': '{"songId":"a","position":3}' } }]);
    localStorage.removeItem('nemora.sound');
    localStorage.removeItem('nemora.resumePosition');
  });

  it('flushPersistShadow returns false on timeout without marking unconfirmed data saved, and snapshot ignores in-place array mutations', async () => {
    const arr = ['x', 'y'];
    const snap = snapshotQueueComposition({ currentSongIndex: 0, queue: arr, queueType: 'songs' });
    arr.push('z');
    const mutated = snapshotQueueComposition({ currentSongIndex: 0, queue: arr, queueType: 'songs' });
    expect(isSameQueueComposition(snap, mutated)).toBe(false);

    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    let resolveSlow!: (v: { queueRev: string }) => void;
    ipcMock.mockImplementationOnce(
      () =>
        new Promise<{ queueRev: string }>((resolve) => {
          resolveSlow = resolve;
        })
    );
    setStoreQueueAndPlayback({ currentSongIndex: 0, queue: ['slow-1'], queueType: 'songs' }, 1, 'slow-1');
    const ok = await flushPersistShadow(25);
    expect(ok).toBe(false);
    expect(warnSpy).toHaveBeenCalled();

    // Clean up pending promise
    resolveSlow({ queueRev: 'rev-slow' });
    await Promise.resolve();
  });
});
