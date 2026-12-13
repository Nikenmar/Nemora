import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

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

let capturedRangeChanged: ((range: { startIndex: number; endIndex: number }) => void) | undefined;
let renderedWindow = { start: 0, end: 19 };

vi.mock('../src/components/VirtualizedList', () => ({
  default: ({
    totalCount,
    data,
    itemContent,
    onRangeChanged
  }: {
    totalCount?: number;
    data?: unknown[];
    itemContent: (index: number, item?: unknown) => React.ReactNode;
    onRangeChanged?: (range: { startIndex: number; endIndex: number }) => void;
  }) => {
    capturedRangeChanged = onRangeChanged;
    if (data !== undefined) {
      return createElement(
        'div',
        { className: 'mock-virtualized-list' },
        data.map((item, idx) => createElement('div', { key: idx }, itemContent(idx, item)))
      );
    }
    const count = totalCount ?? 0;
    const lo = Math.min(renderedWindow.start, Math.max(0, count - 1));
    const hi = Math.min(renderedWindow.end, count - 1);
    const items: React.ReactNode[] = [];
    for (let i = lo; i <= hi; i += 1) {
      items.push(createElement('div', { key: i }, itemContent(i)));
    }
    return createElement('div', { className: 'mock-virtualized-list', 'data-total': count }, items);
  }
}));

vi.mock('../src/components/SongsPage/Song', () => ({
  default: ({
    songId,
    title,
    index,
    onPlayClick,
    selectAllHandler
  }: {
    songId: string;
    title: string;
    index: number;
    onPlayClick?: (id: string) => void;
    selectAllHandler?: (upToId?: string) => void;
  }) =>
    createElement(
      'div',
      { className: 'song-row', 'data-song-id': songId, 'data-index': index },
      [
        createElement('span', { key: 't', className: 'song-title' }, title),
        createElement(
          'button',
          { key: 'p', className: 'play-btn', onClick: () => onPlayClick?.(songId) },
          'play'
        ),
        createElement(
          'button',
          { key: 's', className: 'shift-btn', onClick: () => selectAllHandler?.(songId) },
          'shift'
        )
      ]
    )
}));

import { computeNextSelection, playableSongIdsFromKeys } from '../src/components/SongsPage/songSelection';
import {
  SONGS_MAX_CACHED_PAGES,
  SONGS_MAX_CONCURRENT,
  SongsPageLoader,
  type SongsPageLoaderApi
} from '../src/components/SongsPage/songsPageLoader';
import SongsPage from '../src/components/SongsPage/SongsPage';
import { AppUpdateContext, type AppUpdateContextType } from '../src/contexts/AppUpdateContext';
import { createPlaybackIntent } from '../src/other/playbackIntent';
import { store } from '../src/store';

type Deferred<T> = ReturnType<typeof Promise.withResolvers<T>>;

const makeAudio = (i: number, blocked = false): AudioInfo => ({
  songId: `song-${i}`,
  title: `Track ${i}`,
  duration: 180,
  path: `/music/${i}.flac`,
  artworkPaths: { isDefaultArtwork: true, artworkPath: '', optimizedArtworkPath: '' },
  isAFavorite: false,
  isBlacklisted: blocked,
  isArtworkAvailable: false,
  addedDate: i
});

const makeDatasetApi = (
  total: number,
  options: { revision?: () => number; blockedSet?: Set<number> } = {}
) => {
  const pageCalls: { start: number; end: number; sort?: SongSortTypes; filter?: SongFilterTypes }[] = [];
  const keyCalls: { sort?: SongSortTypes; filter?: SongFilterTypes }[] = [];
  const getRev = options.revision ?? (() => 1);
  const blockedSet = options.blockedSet ?? new Set<number>();

  const api: SongsPageLoaderApi = {
    getAllSongs: vi.fn(async (sort, filter, pagination) => {
      const start = Math.max(0, pagination?.start ?? 0);
      const end = Math.min(total, pagination?.end ?? total);
      pageCalls.push({ start, end, sort, filter });
      const rows: AudioInfo[] = [];
      for (let i = start; i < end; i += 1) rows.push(makeAudio(i, blockedSet.has(i)));
      return {
        data: rows,
        sortType: sort ?? 'aToZ',
        start,
        end,
        total,
        revision: getRev()
      };
    }),
    getSongKeys: vi.fn(async (sort, filter) => {
      keyCalls.push({ sort, filter });
      const ids: string[] = [];
      const blockedIndices: number[] = [];
      for (let i = 0; i < total; i += 1) {
        ids.push(`song-${i}`);
        if (blockedSet.has(i)) blockedIndices.push(i);
      }
      return { revision: getRev(), total, start: 0, end: total, ids, blockedIndices };
    })
  };
  return { api, pageCalls, keyCalls };
};

const flushMicrotasks = async (times = 4) => {
  for (let i = 0; i < times; i += 1) await Promise.resolve();
};

describe('D2: pure songSelection helpers', () => {
  it('selects Shift ranges forward and backward across 20,000 IDs without mutating input or overflowing stack', () => {
    const ordered = Array.from({ length: 20_000 }, (_, i) => `s-${i}`);
    const input = ['s-10'];
    const fwd = computeNextSelection(input, ordered, 's-15');
    expect(input).toEqual(['s-10']); // never mutated
    expect(fwd).toEqual(['s-10', 's-11', 's-12', 's-13', 's-14', 's-15']);

    // Backward range from s-15 to s-12 preserves existing items and appends in reverse order without dupes
    const back = computeNextSelection(['s-15'], ordered, 's-12');
    expect(back).toEqual(['s-15', 's-14', 's-13', 's-12']);

    // Shift across evicted pages (anchor at 5, target at 5005)
    const wide = computeNextSelection(['s-5'], ordered, 's-5005');
    expect(wide).toHaveLength(5001);
    expect(wide[0]).toBe('s-5');
    expect(wide[5000]).toBe('s-5005');

    // Ctrl+A on 20,000 IDs
    const all = computeNextSelection([], ordered);
    expect(all).toHaveLength(20_000);
    expect(all[19_999]).toBe('s-19999');

    // Anchor disappeared after revision change: never mixes stale index, adds target cleanly
    const staleAnchor = computeNextSelection(['gone-id'], ordered, 's-42');
    expect(staleAnchor).toEqual(['gone-id', 's-42']);
  });

  it('playableSongIdsFromKeys excludes blockedIndices while preserving order and duplicates', () => {
    const keys: OrderedSongKeys = {
      revision: 1,
      total: 5,
      start: 0,
      end: 5,
      ids: ['a', 'b', 'a', 'c', 'd'],
      blockedIndices: [1, 3]
    };
    expect(playableSongIdsFromKeys(keys)).toEqual(['a', 'a', 'd']);
  });
});

describe('D2: SongsPageLoader boundaries, LRU, concurrency, drift and errors', () => {
  it('handles boundary library sizes 0, 1, 49, 50, 51, 100, 101 cleanly', async () => {
    for (const size of [0, 1, 49, 50, 51, 100, 101]) {
      const { api, pageCalls } = makeDatasetApi(size);
      const loader = new SongsPageLoader(api, { prefetchAhead: false });
      loader.reset('aToZ', 'notSelected', 0);
      await flushMicrotasks();

      const snap = loader.getSnapshot();
      expect(snap.status).toBe('ready');
      expect(snap.total).toBe(size);
      expect(pageCalls).toHaveLength(1);
      expect(pageCalls[0].start).toBe(0);
      if (size > 0) {
        expect(loader.getRow(0)?.songId).toBe('song-0');
        const lastIdx = Math.min(49, size - 1);
        expect(loader.getRow(lastIdx)?.songId).toBe(`song-${lastIdx}`);
      }
      if (size > 50) {
        // Scroll to the very last item -> loads exact last page only
        loader.setVisibleRange(size - 1, size - 1);
        await flushMicrotasks();
        expect(loader.getRow(size - 1)?.songId).toBe(`song-${size - 1}`);
        expect(loader.getRow(size)).toBeUndefined();
      }
      loader.dispose();
    }
  });

  it('restores a far scroll position directly, bounds LRU cache while protecting visible pages, and caps concurrency', async () => {
    const { api, pageCalls } = makeDatasetApi(20_000);
    const loader = new SongsPageLoader(api, { prefetchAhead: false });

    // Restore offset 1510 -> fetches ONLY page 30 ([1500, 1550)), never pages 0..29!
    loader.reset('aToZ', 'notSelected', 1510);
    await flushMicrotasks();
    expect(pageCalls).toEqual([{ start: 1500, end: 1550, sort: 'aToZ', filter: 'notSelected' }]);
    expect(loader.getRow(1510)?.songId).toBe('song-1510');

    // 20 jumps across distant pages -> cached pages never exceed SONGS_MAX_CACHED_PAGES
    for (let step = 0; step < 20; step += 1) {
      const row = step * 250;
      loader.setVisibleRange(row, row + 18);
      await flushMicrotasks();
      expect(loader.getSnapshot().pages.size).toBeLessThanOrEqual(SONGS_MAX_CACHED_PAGES);
      expect(loader.getRow(row)?.songId).toBe(`song-${row}`);
    }
    expect(loader.getSnapshot().activeRequests).toBe(0);

    // Concurrency cap test with controlled deferreds
    let active = 0;
    let peakActive = 0;
    const pending: Deferred<PaginatedResult<AudioInfo, SongSortTypes>>[] = [];
    const slowApi: SongsPageLoaderApi = {
      getAllSongs: vi.fn((_sort, _filter, _pagination) => {
        active += 1;
        peakActive = Math.max(peakActive, active);
        const d: Deferred<PaginatedResult<AudioInfo, SongSortTypes>> = Promise.withResolvers();
        pending.push(d);
        return d.promise.finally(() => {
          active -= 1;
        });
      }),
      getSongKeys: vi.fn()
    };

    const conc = new SongsPageLoader(slowApi, { prefetchAhead: false });
    conc.reset('aToZ', 'notSelected', 0);
    pending.shift()!.resolve({
      data: Array.from({ length: 50 }, (_, i) => makeAudio(i)),
      sortType: 'aToZ',
      start: 0,
      end: 50,
      total: 1000,
      revision: 1
    });
    await flushMicrotasks(8);
    expect(conc.getSnapshot().activeRequests).toBe(0);

    // Ask for 4 pages at once (rows 100..299 -> pages 2,3,4,5): max 2 in flight at once!
    conc.setVisibleRange(100, 299);
    expect(peakActive).toBeLessThanOrEqual(SONGS_MAX_CONCURRENT);
    expect(conc.getSnapshot().activeRequests).toBe(SONGS_MAX_CONCURRENT);

    // Jump away to page 10 before pages 4,5 start -> stale queued pages 4,5 dropped!
    conc.setVisibleRange(500, 515);
    while (pending.length > 0) {
      pending.shift()!.resolve({
        data: [],
        sortType: 'aToZ',
        start: 0,
        end: 0,
        total: 1000,
        revision: 1
      });
      await flushMicrotasks(8);
    }
    expect(conc.getSnapshot().activeRequests).toBe(0);
    // Only initial page 0, first two in-flight pages (2,3), and jump target page 10 were requested (pages 4,5 dropped!).
    expect(vi.mocked(slowApi.getAllSongs)).toHaveBeenCalledTimes(4);
    loader.dispose();
    conc.dispose();
  });

  it('detects server revision drift across pages, drops stale cache/keys, and isolates per-page errors', async () => {
    let rev = 1;
    const { api } = makeDatasetApi(200, { revision: () => rev });
    const loader = new SongsPageLoader(api, { prefetchAhead: false });
    loader.reset('aToZ', 'notSelected', 0);
    await flushMicrotasks();
    expect(loader.getSnapshot().revision).toBe(1);
    expect(loader.getSnapshot().pages.has(0)).toBe(true);

    // Server revision bumps to 2 before page 2 is fetched -> loader resets old page 0 and updates revision to 2
    rev = 2;
    loader.setVisibleRange(100, 115);
    await flushMicrotasks(8);
    expect(loader.getSnapshot().revision).toBe(2);
    expect(loader.getSnapshot().pages.has(0)).toBe(false);
    expect(loader.getSnapshot().pages.has(2)).toBe(true);

    // Per-page error keeps other loaded pages intact and does not loop on rangeChanged
    vi.mocked(api.getAllSongs).mockRejectedValueOnce(new Error('DISK_TIMEOUT'));
    loader.setVisibleRange(150, 165);
    await flushMicrotasks();
    expect(loader.getSnapshot().pageErrors.get(3)).toContain('DISK_TIMEOUT');
    expect(loader.getSnapshot().pages.has(2)).toBe(true);

    const callsBefore = vi.mocked(api.getAllSongs).mock.calls.length;
    loader.setVisibleRange(151, 166);
    await flushMicrotasks();
    expect(vi.mocked(api.getAllSongs).mock.calls.length).toBe(callsBefore); // no endless retry in rangeChanged

    // Explicit retry succeeds
    loader.retryPage(3);
    await flushMicrotasks();
    expect(loader.getSnapshot().pageErrors.has(3)).toBe(false);
    expect(loader.getRow(150)?.songId).toBe('song-150');
    loader.dispose();
  });
});

describe('D2: SongsPage integration (paged startup, S1 intent before keys, Shift/Ctrl+A/Play)', () => {
  let host: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    renderedWindow = { start: 0, end: 19 };
    capturedRangeChanged = undefined;
    host = document.createElement('div');
    root = createRoot(host);
    store.setState((s) => ({
      ...s,
      currentlyActivePage: { pageTitle: 'Songs', data: { sortingOrder: 'aToZ', scrollTopOffset: 0 } },
      multipleSelectionsData: { isEnabled: false, selectionType: undefined, multipleSelections: [] }
    }));
  });

  afterEach(() => {
    act(() => root.unmount());
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it('loads only the first 50 rows on open, defers compact keys to click/PlayAll/Ctrl+A, and honors S1 intent cancellation before keys resolve', async () => {
    const blocked = new Set([1, 3]);
    const { api, pageCalls, keyCalls } = makeDatasetApi(1_795, { blockedSet: blocked });
    const deferredKeys: Deferred<OrderedSongKeys> = Promise.withResolvers();

    const getSongKeys = vi.fn(api.getSongKeys);
    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      audioLibraryControls: {
        getAllSongs: api.getAllSongs,
        getSongKeys,
        resyncSongsLibrary: vi.fn()
      }
    });

    const playbackIntent = createPlaybackIntent();
    const createQueue = vi.fn();
    const playSong = vi.fn();
    const toggleMultipleSelections = vi.fn();

    const ctx = {
      createQueue,
      playSong,
      playbackIntent,
      updateCurrentlyActivePageData: vi.fn(),
      toggleMultipleSelections
    } as unknown as AppUpdateContextType;

    await act(async () => {
      root.render(createElement(AppUpdateContext.Provider, { value: ctx }, createElement(SongsPage)));
      await flushMicrotasks();
    });

    // Startup only fetched first 50 rows — never 1,795 rows, and zero getSongKeys calls!
    expect(pageCalls).toEqual([{ start: 0, end: 50, sort: 'aToZ', filter: 'notSelected' }]);
    expect(keyCalls).toHaveLength(0);
    expect(host.textContent).toContain('"count":1795');
    expect(host.querySelectorAll('.song-row')).toHaveLength(20);

    // Click row 2 while getSongKeys is delayed, then another playback intent supersedes it (e.g. Next)
    getSongKeys.mockImplementationOnce(() => deferredKeys.promise);
    const playBtn2 = host.querySelector('[data-song-id="song-2"] .play-btn') as HTMLButtonElement;
    act(() => playBtn2.click());
    expect(getSongKeys).toHaveBeenCalledTimes(1);

    // Supersede S1 intent BEFORE keys resolve -> stale click must NOT even call createQueue!
    playbackIntent.begin();
    await act(async () => {
      deferredKeys.resolve({
        revision: 1,
        total: 1_795,
        start: 0,
        end: 1_795,
        ids: Array.from({ length: 1_795 }, (_, i) => `song-${i}`),
        blockedIndices: [1, 3]
      });
      await flushMicrotasks();
    });
    expect(createQueue).not.toHaveBeenCalled();
    expect(playSong).not.toHaveBeenCalled();

    // Fresh click on song-2 succeeds, reuses cached keys, excludes blocked indices [1, 3], plays song-2
    await act(async () => {
      playBtn2.click();
      await flushMicrotasks();
    });
    expect(getSongKeys).toHaveBeenCalledTimes(1); // reused cache!
    expect(createQueue).toHaveBeenCalledTimes(1);
    const passedQueue = createQueue.mock.calls[0][0] as string[];
    expect(passedQueue).toHaveLength(1_793);
    expect(passedQueue).not.toContain('song-1');
    expect(passedQueue).not.toContain('song-3');
    expect(playSong).toHaveBeenCalledWith('song-2', true);

    // Ctrl+A selects all 1,795 visible IDs (including unloaded pages)
    const main = host.querySelector('.songs-list-container') as HTMLElement;
    await act(async () => {
      main.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', ctrlKey: true, bubbles: true }));
      await flushMicrotasks();
    });
    expect(toggleMultipleSelections).toHaveBeenCalledTimes(1);
    expect((toggleMultipleSelections.mock.calls[0][2] as string[])).toHaveLength(1_795);

    // Scroll to row 500 -> fetches page 10 only via onRangeChanged
    renderedWindow = { start: 500, end: 519 };
    await act(async () => {
      capturedRangeChanged?.({ startIndex: 500, endIndex: 519 });
      await flushMicrotasks();
    });
    expect(pageCalls.some((c) => c.start === 500 && c.end === 550)).toBe(true);
  });
});
