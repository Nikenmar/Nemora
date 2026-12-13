import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const ipcMock = vi.fn();

vi.mock('@platform/ipc', () => ({
  ipc: (...args: unknown[]) => ipcMock(...args)
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async () => () => undefined)
}));

vi.mock('../src/i18n', () => ({
  default: { t: (key: string) => key }
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key
  })
}));

vi.mock('../src/components/SongsPage/SongCard', () => ({
  default: ({ songId, title }: { songId: string; title: string }) =>
    createElement('div', { className: 'song-card', 'data-song-id': songId }, title)
}));

vi.mock('../src/components/ArtistPage/Artist', () => ({
  Artist: ({ artistId, name }: { artistId: string; name: string }) =>
    createElement('div', { className: 'artist-card', 'data-artist-id': artistId }, name)
}));

vi.mock('../src/components/HomePage/ContinueHero', () => ({
  default: () => createElement('div', { className: 'mock-continue-hero' })
}));

vi.mock('../src/components/HomePage/ForYouShelf', () => ({
  default: () => createElement('div', { className: 'mock-for-you-shelf' })
}));

import { store } from '../src/store';
import HomePage from '../src/components/HomePage/HomePage';
import MixOfTheDay, { resetMixMetaCacheForTest } from '../src/components/HomePage/MixOfTheDay';
import { AppUpdateContext, type AppUpdateContextType } from '../src/contexts/AppUpdateContext';
import { usePlaylistSongs } from '../src/hooks/usePlaylist';
import {
  invalidateForYouCache,
  loadMix,
  mixStore,
  resetForYouStateForTest,
  type Mix
} from '../src/other/forYou';

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
}

const createDeferred = <T,>(): Deferred<T> => {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
};

const flushMicrotasks = async (rounds = 8) => {
  for (let i = 0; i < rounds; i += 1) {
    await Promise.resolve();
  }
};

const makeSong = (
  id: string,
  artistId: string,
  opts?: { duration?: number; artworkPath?: string; optimizedArtworkPath?: string; isDefault?: boolean }
): SongData =>
  ({
    songId: id,
    title: `Title ${id}`,
    path: `C:/music/${id}.flac`,
    duration: opts?.duration ?? 180,
    isAFavorite: false,
    isBlacklisted: false,
    isArtworkAvailable: !opts?.isDefault,
    artworkPaths: {
      isDefaultArtwork: Boolean(opts?.isDefault),
      artworkPath: opts?.artworkPath ?? `http://nemora.localhost/covers/${id}-512.webp`,
      optimizedArtworkPath: opts?.optimizedArtworkPath ?? `http://nemora.localhost/covers/${id}-128.webp`
    },
    artists: [{ artistId, name: `Artist ${artistId}` }]
  }) as unknown as SongData;

const makeArtist = (artistId: string): Artist =>
  ({
    artistId,
    name: `Artist ${artistId}`,
    songs: [],
    artworkPaths: { isDefaultArtwork: true, artworkPath: '', optimizedArtworkPath: '' },
    isAFavorite: false
  }) as unknown as Artist;

const makeContext = (): AppUpdateContextType =>
  ({
    updateContextMenuData: vi.fn(),
    changePromptMenuData: vi.fn(),
    addNewNotifications: vi.fn(),
    changeCurrentActivePage: vi.fn(),
    createQueue: vi.fn(),
    playSong: vi.fn(),
    updateQueueData: vi.fn(),
    updateMultipleSelections: vi.fn(),
    toggleMultipleSelections: vi.fn(),
    updatePageHistoryIndex: vi.fn(),
    updateCurrentlyActivePageData: vi.fn()
  }) as unknown as AppUpdateContextType;

type ResizeCb = (entries: ResizeObserverEntry[]) => void;

describe('H1: HomePage shelves, usePlaylistSongs, forYou and MixOfTheDay', () => {
  let container: HTMLDivElement;
  let root: Root | null = null;
  let resizeCallbacks: ResizeCb[] = [];

  const emitResize = async (width: number, height = 900) => {
    await act(async () => {
      for (const cb of resizeCallbacks) {
        cb([{ contentRect: { width, height } } as ResizeObserverEntry]);
      }
      await flushMicrotasks();
    });
  };

  beforeEach(() => {
    (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
    resizeCallbacks = [];
    ipcMock.mockReset();
    resetForYouStateForTest();
    resetMixMetaCacheForTest();

    class FakeResizeObserver {
      private cb: ResizeCb;
      constructor(cb: ResizeCb) {
        this.cb = cb;
      }
      observe() {
        resizeCallbacks.push(this.cb);
      }
      unobserve() {}
      disconnect() {
        resizeCallbacks = resizeCallbacks.filter((x) => x !== this.cb);
      }
    }
    vi.stubGlobal('ResizeObserver', FakeResizeObserver);

    (window as unknown as { api: unknown }).api = {
      properties: { isInDevelopment: false }
    };

    store.setState((state) => ({
      ...state,
      multipleSelectionsData: { isEnabled: false, selectionType: undefined, multipleSelections: [] }
    }));
  });

  afterEach(() => {
    if (root) {
      act(() => {
        root?.unmount();
      });
    }
    root = null;
    container.remove();
    vi.unstubAllGlobals();
    vi.useRealTimers();
    vi.clearAllMocks();
  });

  it('HomePage avoids duplicate initial fetches, does 0 IPC on shrink, tops up without refetching playlist on widen, and drops stale clear responses', async () => {
    const historyIds = Array.from({ length: 30 }, (_, i) => `h-${i + 1}`);
    const latestSongs = Array.from({ length: 9 }, (_, i) => makeSong(`lat-${i + 1}`, `art-lat-${i + 1}`));
    let currentHistoryIds = [...historyIds];
    let delayedHistory: Deferred<SongData[]> | null = null;

    const getAllSongs = vi.fn(async () => ({
      data: latestSongs,
      total: 9,
      start: 0,
      end: 9,
      sortType: 'dateAddedAscending'
    }));
    const getPlaylistData = vi.fn(async (ids?: string[]) => {
      if (ids?.[0] === 'History') {
        return [{ playlistId: 'History', name: 'History', songs: [...currentHistoryIds] }];
      }
      if (ids?.[0] === 'Favorites') {
        return [{ playlistId: 'Favorites', name: 'Favorites', songs: [] }];
      }
      return [];
    });
    const getSongInfo = vi.fn(
      async (ids: string[], _sort?: unknown, _filter?: unknown, limit?: number) => {
        if (delayedHistory && ids.length === historyIds.length) {
          return delayedHistory.promise;
        }
        const cap = limit && limit > 0 ? limit : ids.length;
        return ids.slice(0, cap).map((id) => makeSong(id, `art-${id}`));
      }
    );
    const getArtistData = vi.fn(async (ids: string[], _sort?: unknown, _filter?: unknown, limit?: number) => {
      const cap = limit && limit > 0 ? limit : ids.length;
      return ids.slice(0, cap).map((id) => makeArtist(id));
    });

    ipcMock.mockResolvedValue({ day: '2026-12-13', songs: [], island: null, newArtist: null } satisfies Mix);

    (window as unknown as { api: unknown }).api = {
      properties: { isInDevelopment: false },
      audioLibraryControls: { getAllSongs, getSongInfo },
      playlistsData: { getPlaylistData },
      artistsData: { getArtistData }
    };

    // Simulate container with known 1400px width (7 song cards, 8 artists) before observer fires.
    Object.defineProperty(HTMLElement.prototype, 'clientWidth', {
      configurable: true,
      get: () => 1400
    });

    await act(async () => {
      root!.render(
        createElement(AppUpdateContext.Provider, { value: makeContext() }, createElement(HomePage))
      );
      await flushMicrotasks();
    });

    // Observer delivering the same 1400px must trigger ZERO extra requests.
    await emitResize(1400);

    expect(getAllSongs).toHaveBeenCalledTimes(1);
    expect(getPlaylistData.mock.calls.filter((c) => c[0]?.[0] === 'History')).toHaveLength(1);
    expect(getPlaylistData.mock.calls.filter((c) => c[0]?.[0] === 'Favorites')).toHaveLength(1);
    // Empty Favorites must never call getSongInfo([]) or getArtistData([]).
    expect(getSongInfo).toHaveBeenCalledTimes(1);
    expect(getSongInfo).toHaveBeenLastCalledWith(historyIds, undefined, undefined, 12, true);
    expect(getArtistData).toHaveBeenCalledTimes(1);

    // Shrink window 1400 -> 900 (5 song cards, 5 artists): ZERO IPC calls!
    getPlaylistData.mockClear();
    getSongInfo.mockClear();
    getArtistData.mockClear();
    await emitResize(900);
    expect(getPlaylistData).not.toHaveBeenCalled();
    expect(getSongInfo).not.toHaveBeenCalled();
    expect(getArtistData).not.toHaveBeenCalled();

    // Widen window 900 -> 2000 (11 song cards -> needs 16, 11 artists):
    // tops up details & artists WITHOUT re-fetching History or Favorites playlists!
    await emitResize(2000);
    expect(getPlaylistData).not.toHaveBeenCalled();
    expect(getSongInfo).toHaveBeenCalledTimes(1);
    expect(getSongInfo).toHaveBeenLastCalledWith(historyIds, undefined, undefined, 16, true);
    expect(getArtistData).toHaveBeenCalledTimes(1);

    // Synthetic rescan batch (10 events with empty eventData): exactly ONE refresh per shelf.
    getAllSongs.mockClear();
    getPlaylistData.mockClear();
    getSongInfo.mockClear();
    getArtistData.mockClear();
    const rescanBatch = [
      'songs',
      'artists',
      'albums',
      'genres',
      'userData/musicFolder',
      'songs/newSong',
      'genres/newGenre',
      'songs/deletedSong',
      'genres/deletedGenre',
      'songs/updatedSong'
    ].map((dataType) => ({ dataType, eventData: [] }));

    await act(async () => {
      document.dispatchEvent(new CustomEvent('app/dataUpdates', { detail: rescanBatch }));
      await flushMicrotasks();
    });

    expect(getAllSongs).toHaveBeenCalledTimes(1);
    expect(getPlaylistData.mock.calls.filter((c) => c[0]?.[0] === 'History')).toHaveLength(1);
    expect(getPlaylistData.mock.calls.filter((c) => c[0]?.[0] === 'Favorites')).toHaveLength(1);
    expect(getSongInfo).toHaveBeenCalledTimes(1);
    expect(getArtistData).toHaveBeenCalledTimes(1);

    // Stale history response arriving AFTER history is cleared must never resurrect old songs or artists.
    delayedHistory = createDeferred<SongData[]>();
    await act(async () => {
      document.dispatchEvent(
        new CustomEvent('app/dataUpdates', { detail: [{ dataType: 'playlists/history', eventData: [] }] })
      );
      await flushMicrotasks();
    });
    // Now history is cleared while the previous getSongInfo is still pending.
    currentHistoryIds = [];
    await act(async () => {
      document.dispatchEvent(
        new CustomEvent('app/dataUpdates', { detail: [{ dataType: 'playlists/history', eventData: [] }] })
      );
      await flushMicrotasks();
    });
    // Now the stale delayed response resolves with old songs.
    await act(async () => {
      delayedHistory!.resolve(historyIds.slice(0, 12).map((id) => makeSong(id, `art-${id}`)));
      await flushMicrotasks();
    });

    expect(container.querySelectorAll('.recently-played-songs-container .song-card')).toHaveLength(0);
    expect(container.querySelectorAll('.artists-list-container .artist-card')).toHaveLength(0);

    delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
  });

  it('usePlaylistSongs delegates early limit without blind slice and does 0 IPC on shrink', async () => {
    const ids = ['missing-1', 's-1', 's-2', 's-3', 's-4', 's-5', 's-6'];
    const getSongInfo = vi.fn(
      async (inputIds: string[], _order?: unknown, _filter?: unknown, limit?: number) => {
        const valid = inputIds.filter((id) => !id.startsWith('missing-'));
        const cap = limit && limit > 0 ? limit : valid.length;
        return valid.slice(0, cap).map((id) => makeSong(id, `art-${id}`));
      }
    );
    (window as unknown as { api: unknown }).api = {
      audioLibraryControls: { getSongInfo }
    };

    let latestResult: SongData[] = [];
    const Harness = ({ limit }: { limit?: number }) => {
      latestResult = usePlaylistSongs(ids, 'addedOrder', 'notSelected', limit);
      return createElement('div', null, latestResult.map((s) => s.songId).join(','));
    };

    await act(async () => {
      root!.render(createElement(Harness, { limit: 5 }));
      await flushMicrotasks();
    });

    // Full ID list was passed (NOT ids.slice(0, 5)), so missing-1 didn't shorten the 5-item preview!
    expect(getSongInfo).toHaveBeenCalledTimes(1);
    expect(getSongInfo).toHaveBeenCalledWith(ids, 'addedOrder', 'notSelected', 5, true);
    expect(latestResult.map((s) => s.songId)).toEqual(['s-1', 's-2', 's-3', 's-4', 's-5']);

    // Shrinking limit 5 -> 3 must do 0 IPC and slice locally.
    getSongInfo.mockClear();
    await act(async () => {
      root!.render(createElement(Harness, { limit: 3 }));
      await flushMicrotasks();
    });
    expect(getSongInfo).not.toHaveBeenCalled();
    expect(latestResult.map((s) => s.songId)).toEqual(['s-1', 's-2', 's-3']);

    // Widening limit 3 -> 6 tops up via IPC.
    await act(async () => {
      root!.render(createElement(Harness, { limit: 6 }));
      await flushMicrotasks();
    });
    expect(getSongInfo).toHaveBeenCalledTimes(1);
    expect(latestResult.map((s) => s.songId)).toEqual(['s-1', 's-2', 's-3', 's-4', 's-5', 's-6']);
  });

  it('forYou loadMix(true) never coalesces with loadMix(false), ignores stale read responses, and refreshes across midnight', async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-12-13T23:59:50'));

    const slowRead = createDeferred<Mix>();
    const fastFresh = createDeferred<Mix>();
    const nextDayMix: Mix = {
      day: '2026-12-14',
      island: null,
      newArtist: null,
      songs: [{ songId: 'next-day-1', part: 'favourite' }]
    };

    ipcMock.mockImplementation((_cmd: string, args: { fresh: boolean; today: string }) => {
      if (args.today === '2026-12-14') return Promise.resolve(nextDayMix);
      if (args.fresh) return fastFresh.promise;
      return slowRead.promise;
    });

    const pRead = loadMix(false);
    const pFresh = loadMix(true);

    // fresh=true was NOT coalesced with the pending read!
    expect(ipcMock).toHaveBeenCalledTimes(2);
    expect(ipcMock.mock.calls[0][1].fresh).toBe(false);
    expect(ipcMock.mock.calls[1][1].fresh).toBe(true);

    const freshMix: Mix = {
      day: '2026-12-13',
      island: 'Indie',
      newArtist: null,
      songs: [{ songId: 'fresh-1', part: 'favourite' }]
    };
    const staleMix: Mix = {
      day: '2026-12-13',
      island: 'Old',
      newArtist: null,
      songs: [{ songId: 'stale-1', part: 'favourite' }]
    };

    fastFresh.resolve(freshMix);
    await pFresh;
    expect(mixStore.state).toEqual(freshMix);

    // Late read resolves AFTER fresh=true: must NOT overwrite the freshly created mix!
    slowRead.resolve(staleMix);
    await pRead;
    expect(mixStore.state).toEqual(freshMix);

    // Cached read on the same day with same settings does 0 IPC.
    ipcMock.mockClear();
    const cached = await loadMix(false);
    expect(cached).toEqual(freshMix);
    expect(ipcMock).not.toHaveBeenCalled();

    // Crossing local midnight triggers a fresh IPC fetch for the new day.
    vi.setSystemTime(new Date('2026-12-14T00:00:05'));
    const midnight = await loadMix(false);
    expect(ipcMock).toHaveBeenCalledTimes(1);
    expect(ipcMock.mock.calls[0][1].today).toBe('2026-12-14');
    expect(midnight).toEqual(nextDayMix);

    // Explicit cache invalidation forces re-fetch even on the same day.
    ipcMock.mockClear();
    invalidateForYouCache();
    await loadMix(false);
    expect(ipcMock).toHaveBeenCalledTimes(1);
  });

  it('MixOfTheDay prefers 512px artworkPath with 128px fallback, computes full mix duration, and caches across remounts', async () => {
    const mix: Mix = {
      day: '2026-12-13',
      island: null,
      newArtist: null,
      songs: [
        { songId: 'm1', part: 'favourite' },
        { songId: 'm2', part: 'favourite' },
        { songId: 'm3', part: 'favourite' },
        { songId: 'm4', part: 'favourite' },
        { songId: 'm5', part: 'favourite' },
        { songId: 'm6', part: 'favourite' }
      ]
    };
    ipcMock.mockResolvedValue(mix);

    const getSongInfo = vi.fn(async () => [
      // Default cover -> skipped for covers, still counted in duration
      makeSong('m1', 'a1', { duration: 120, isDefault: true }),
      // 512px preferred
      makeSong('m2', 'a2', { duration: 180, artworkPath: 'http://nemora.localhost/512/c1.webp', optimizedArtworkPath: 'http://nemora.localhost/128/c1.webp' }),
      // Duplicate of c1 -> skipped for covers, still counted in duration
      makeSong('m3', 'a3', { duration: 180, artworkPath: 'http://nemora.localhost/512/c1.webp', optimizedArtworkPath: 'http://nemora.localhost/128/c1.webp' }),
      // Missing 512px -> falls back to 128px optimizedArtworkPath
      makeSong('m4', 'a4', { duration: 180, artworkPath: '', optimizedArtworkPath: 'http://nemora.localhost/128/c2.webp' }),
      makeSong('m5', 'a5', { duration: 180, artworkPath: 'http://nemora.localhost/512/c3.webp', optimizedArtworkPath: 'http://nemora.localhost/128/c3.webp' }),
      // 4th distinct cover + 6th song duration still included (total = 1020s = 17m)
      makeSong('m6', 'a6', { duration: 180, artworkPath: 'http://nemora.localhost/512/c4.webp', optimizedArtworkPath: 'http://nemora.localhost/128/c4.webp' })
    ]);
    (window as unknown as { api: unknown }).api = {
      audioLibraryControls: { getSongInfo }
    };

    await act(async () => {
      root!.render(
        createElement(AppUpdateContext.Provider, { value: makeContext() }, createElement(MixOfTheDay))
      );
      await flushMicrotasks();
    });

    expect(getSongInfo).toHaveBeenCalledTimes(1);
    const imgs = Array.from(container.querySelectorAll('.mix-sleeves img')).map((el) =>
      el.getAttribute('src')
    );
    expect(imgs).toEqual([
      'http://nemora.localhost/512/c1.webp',
      'http://nemora.localhost/128/c2.webp',
      'http://nemora.localhost/512/c3.webp',
      'http://nemora.localhost/512/c4.webp'
    ]);
    // Total duration across all 6 tracks = 1020s = 17 minutes
    expect(container.querySelector('.mix-duration')?.textContent).toContain('"minutes":17');

    // Unmount and remount MixOfTheDay (returning to Home on the same day): 0 extra getSongInfo calls!
    getSongInfo.mockClear();
    await act(async () => {
      root!.unmount();
      root = createRoot(container);
      root.render(
        createElement(AppUpdateContext.Provider, { value: makeContext() }, createElement(MixOfTheDay))
      );
      await flushMicrotasks();
    });
    expect(getSongInfo).not.toHaveBeenCalled();
  });
});
