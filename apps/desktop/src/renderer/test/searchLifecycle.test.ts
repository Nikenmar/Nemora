import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async () => () => undefined)
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (k: string) => k }),
  Trans: ({ i18nKey }: { i18nKey: string }) => i18nKey
}));

vi.mock('../src/i18n', () => ({
  default: { t: (k: string) => k }
}));

import SearchPage from '../src/components/SearchPage/SearchPage';
import { AppUpdateContext, type AppUpdateContextType } from '../src/contexts/AppUpdateContext';
import { dispatch, store } from '../src/store';

type Deferred<T> = ReturnType<typeof Promise.withResolvers<T>>;

const makeSong = (songId: string, title: string): SongData => ({
  songId,
  title,
  artists: [{ artistId: 'ar-1', name: 'Artist 1' }],
  album: { albumId: 'al-1', name: 'Album 1' },
  duration: 180,
  artworkPaths: { isDefaultArtwork: true, artworkPath: '', optimizedArtworkPath: '' },
  path: `/music/${songId}.flac`,
  isAFavorite: false,
  isBlacklisted: false,
  addedDate: 0,
  modifiedDate: 0,
  paletteData: undefined
});

const makeResult = (title: string, extra: Partial<SearchResult> = {}): SearchResult => ({
  albums: [],
  artists: [],
  songs: [makeSong(`id-${title}`, title)],
  playlists: [],
  genres: [],
  availableResults: [title],
  ...extra
});

const emptyResult = (): SearchResult => ({
  albums: [],
  artists: [],
  songs: [],
  playlists: [],
  genres: [],
  availableResults: []
});

describe('S2: search lifecycle, debounce cancellation and history', () => {
  let host: HTMLDivElement;
  let root: Root;
  let searchMock: ReturnType<typeof vi.fn>;
  let cancelPendingSearchHistoryMock: ReturnType<typeof vi.fn>;
  let clearSearchHistoryMock: ReturnType<typeof vi.fn>;
  let getUserDataMock: ReturnType<typeof vi.fn>;

  const setSearchKeyword = (keyword: string) => {
    dispatch({
      type: 'UPDATE_NAVIGATION_HISTORY',
      data: {
        pageHistoryIndex: 0,
        history: [{ pageTitle: 'Search', data: { keyword } }]
      }
    });
  };

  const renderSearchPage = () => {
    const ctx = {
      updateCurrentlyActivePageData: (cb: (d: PageData) => PageData) => {
        const current = store.state.currentlyActivePage.data ?? {};
        const next = cb(current);
        setSearchKeyword((next.keyword as string) ?? '');
      },
      changeCurrentActivePage: vi.fn(),
      toggleMultipleSelections: vi.fn(),
      createQueue: vi.fn(),
      playSong: vi.fn(),
      updateSongPosition: vi.fn(),
      updateContextMenuData: vi.fn(),
      changePromptMenuData: vi.fn(),
      addNewNotifications: vi.fn()
    } as unknown as AppUpdateContextType;

    act(() => {
      root.render(
        createElement(AppUpdateContext.Provider, { value: ctx }, createElement(SearchPage))
      );
    });
  };

  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    vi.stubGlobal(
      'ResizeObserver',
      class {
        observe() {}
        unobserve() {}
        disconnect() {}
      }
    );

    searchMock = vi.fn(async () => emptyResult());
    cancelPendingSearchHistoryMock = vi.fn();
    clearSearchHistoryMock = vi.fn(async () => true);
    getUserDataMock = vi.fn(async () => ({ recentSearches: [] }));

    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      search: {
        search: searchMock,
        cancelPendingSearchHistory: cancelPendingSearchHistoryMock,
        clearSearchHistory: clearSearchHistoryMock
      },
      userData: { getUserData: getUserDataMock },
      audioLibraryControls: { getSongInfo: vi.fn(async () => []) },
      log: { sendToSystemLogs: vi.fn(async () => undefined) }
    });

    setSearchKeyword('');
    host = document.createElement('div');
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it('cancels debounce timer when input is cleared before 250ms and makes zero search calls', async () => {
    renderSearchPage();

    act(() => setSearchKeyword('wave'));
    await act(async () => {
      vi.advanceTimersByTime(90);
    });

    act(() => setSearchKeyword(''));
    await act(async () => {
      vi.advanceTimersByTime(3000);
    });

    expect(searchMock).not.toHaveBeenCalled();
    expect(host.querySelectorAll('.song-title')).toHaveLength(0);
    expect(host.querySelector('.search-start-placeholder')).not.toBeNull();
  });

  it('ignores an already in-flight search response that resolves after clearing input', async () => {
    const defWave: Deferred<SearchResult> = Promise.withResolvers();
    searchMock.mockReturnValueOnce(defWave.promise);
    renderSearchPage();

    act(() => setSearchKeyword('wave'));
    await act(async () => {
      vi.advanceTimersByTime(250);
    });
    expect(searchMock).toHaveBeenCalledTimes(1);

    act(() => setSearchKeyword(''));
    await act(async () => {
      defWave.resolve(makeResult('Wave Song', { didYouMean: 'waves' }));
      await Promise.resolve();
    });

    expect(host.querySelectorAll('.song-title')).toHaveLength(0);
    expect(host.querySelector('.did-you-mean')).toBeNull();
    expect(cancelPendingSearchHistoryMock).toHaveBeenCalled();
  });

  it('keeps newer mgmt results when an earlier love request resolves later', async () => {
    const defLove: Deferred<SearchResult> = Promise.withResolvers();
    const defMgmt: Deferred<SearchResult> = Promise.withResolvers();
    searchMock.mockImplementation((_filter: string, value: string) =>
      value === 'love' ? defLove.promise : defMgmt.promise
    );
    renderSearchPage();

    act(() => setSearchKeyword('love'));
    await act(async () => {
      vi.advanceTimersByTime(250);
    });

    act(() => setSearchKeyword('mgmt'));
    await act(async () => {
      vi.advanceTimersByTime(250);
    });

    await act(async () => {
      defMgmt.resolve(makeResult('Little Dark Age', { didYouMean: 'mgmt band' }));
      await Promise.resolve();
    });
    expect(host.textContent).toContain('Little Dark Age');
    expect(host.textContent).toContain('mgmt band');

    await act(async () => {
      defLove.resolve(makeResult('Love Story', { didYouMean: 'lover' }));
      await Promise.resolve();
    });
    expect(host.textContent).toContain('Little Dark Age');
    expect(host.textContent).not.toContain('Love Story');
    expect(host.textContent).not.toContain('lover');
  });

  it('ignores stale response for the same query when active filter changes', async () => {
    const defAll: Deferred<SearchResult> = Promise.withResolvers();
    const defSongs: Deferred<SearchResult> = Promise.withResolvers();
    searchMock.mockImplementation((filter: string) =>
      filter === 'All' ? defAll.promise : defSongs.promise
    );
    renderSearchPage();

    act(() => setSearchKeyword('neon'));
    await act(async () => {
      vi.advanceTimersByTime(250);
    });

    // Click the 'Songs' filter button
    const filterButtons = Array.from(host.querySelectorAll('.search-filters-container button'));
    const songsFilterBtn = filterButtons[1] as HTMLButtonElement | undefined;
    expect(songsFilterBtn).toBeDefined();
    act(() => songsFilterBtn!.click());
    await act(async () => {
      vi.advanceTimersByTime(250);
    });

    await act(async () => {
      defSongs.resolve(makeResult('Neon Song Only'));
      await Promise.resolve();
    });
    expect(host.textContent).toContain('Neon Song Only');

    await act(async () => {
      defAll.resolve(makeResult('Neon From All'));
      await Promise.resolve();
    });
    expect(host.textContent).toContain('Neon Song Only');
    expect(host.textContent).not.toContain('Neon From All');
  });

  it('does not show "no results" placeholder while search is still debouncing or in-flight', async () => {
    const defSlow: Deferred<SearchResult> = Promise.withResolvers();
    searchMock.mockReturnValueOnce(defSlow.promise);
    renderSearchPage();

    act(() => setSearchKeyword('slowquery'));
    expect(host.querySelector('.no-search-results-container')).toBeNull();

    await act(async () => {
      vi.advanceTimersByTime(250);
    });
    expect(host.querySelector('.no-search-results-container')).toBeNull();

    await act(async () => {
      defSlow.resolve(emptyResult());
      await Promise.resolve();
    });
    expect(host.querySelector('.no-search-results-container')).not.toBeNull();
  });

  it('cancels pending search debounce and history save on unmount', async () => {
    renderSearchPage();
    act(() => setSearchKeyword('unmounted'));
    await act(async () => {
      vi.advanceTimersByTime(100);
    });

    act(() => root.unmount());
    await act(async () => {
      vi.advanceTimersByTime(3000);
    });

    expect(searchMock).not.toHaveBeenCalled();
    expect(cancelPendingSearchHistoryMock).toHaveBeenCalled();
  });

  it('keeps error state distinct from "no results" and ignores stale rejections', async () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const defA: Deferred<SearchResult> = Promise.withResolvers();
    const defB: Deferred<SearchResult> = Promise.withResolvers();
    searchMock.mockImplementation((_filter: string, value: string) =>
      value === 'bad' ? defA.promise : defB.promise
    );
    renderSearchPage();

    act(() => setSearchKeyword('bad'));
    await act(async () => {
      vi.advanceTimersByTime(250);
    });
    act(() => setSearchKeyword('good'));
    await act(async () => {
      vi.advanceTimersByTime(250);
    });

    await act(async () => {
      defB.resolve(makeResult('Good Song'));
      await Promise.resolve();
    });
    await act(async () => {
      defA.reject(new Error('stale search failure'));
      await Promise.resolve();
    });

    expect(host.textContent).toContain('Good Song');
    expect(host.querySelector('.no-search-results-container')).toBeNull();

    // Current query error does not masquerade as "No results"
    const defFail: Deferred<SearchResult> = Promise.withResolvers();
    searchMock.mockReturnValueOnce(defFail.promise);
    act(() => setSearchKeyword('broken'));
    await act(async () => {
      vi.advanceTimersByTime(250);
    });
    await act(async () => {
      defFail.reject(new Error('search failed'));
      await Promise.resolve();
    });
    expect(host.querySelector('.no-search-results-container')).toBeNull();
    errSpy.mockRestore();
  });

  it('runtime search history honors cancellation, clearSearchHistory, updateHistory=false and limit 11', async () => {
    const core = await import('@tauri-apps/api/core');
    const invokeMock = vi.mocked(core.invoke);
    const savedHistory: string[][] = [];
    const defLove: Deferred<SearchResult> = Promise.withResolvers();
    const defMgmt: Deferred<SearchResult> = Promise.withResolvers();

    invokeMock.mockImplementation(async (command: string, args?: unknown) => {
      const payload = (args ?? {}) as Record<string, unknown>;
      if (command === 'user_data_set' && payload.key === 'recentSearches') {
        savedHistory.push([...(payload.value as string[])]);
        return undefined;
      }
      if (command === 'library_search') {
        if (payload.value === 'love') return defLove.promise;
        if (payload.value === 'mgmt') return defMgmt.promise;
        return emptyResult();
      }
      return undefined;
    });

    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: 'main' },
        currentWebview: { windowLabel: 'main', label: 'main' }
      }
    };
    const { NemoraRuntime } = await import('@platform/runtime');
    const runtime = new NemoraRuntime();
    // Seed 11 existing entries in runtime cache
    (runtime as unknown as { userData: { recentSearches: string[] } }).userData = {
      recentSearches: ['s1', 's2', 's3', 's4', 's5', 's6', 's7', 's8', 's9', 's10', 's11']
    };

    // search(..., false) never writes history
    await runtime.search('All', 'silent', false);
    vi.advanceTimersByTime(3000);
    expect(savedHistory).toHaveLength(0);

    // Reordered love -> mgmt: only mgmt saves after 2s, deduped and capped at 11
    const pLove = runtime.search('All', 'love', true);
    const pMgmt = runtime.search('All', 'mgmt', true);
    defMgmt.resolve(makeResult('MGMT'));
    await pMgmt;
    defLove.resolve(makeResult('Love'));
    await pLove;

    vi.advanceTimersByTime(1999);
    expect(savedHistory).toHaveLength(0);
    vi.advanceTimersByTime(1);
    expect(savedHistory).toHaveLength(1);
    expect(savedHistory[0]).toHaveLength(11);
    expect(savedHistory[0][0]).toBe('mgmt');
    expect(savedHistory[0]).not.toContain('love');
    expect(savedHistory[0]).not.toContain('s11');

    // Explicit clearSearchHistory cancels a pending 2s save
    await runtime.search('All', 'ephemeral', true);
    await runtime.clearSearchHistory(['mgmt']);
    vi.advanceTimersByTime(3000);
    expect(savedHistory[savedHistory.length - 1]).not.toContain('ephemeral');
    expect(savedHistory[savedHistory.length - 1]).not.toContain('mgmt');

    // cancelPendingSearchHistory stops a pending save without touching stored history
    const countBeforeCancel = savedHistory.length;
    await runtime.search('All', 'aborted', true);
    runtime.cancelPendingSearchHistory();
    vi.advanceTimersByTime(3000);
    expect(savedHistory).toHaveLength(countBeforeCancel);

    // D5: redundant clearSearchHistory([sentinel]) after confirmed save suppresses IPC;
    // a failed write is NOT considered confirmed so the retry still fires.
    await Promise.resolve();
    const countAfterConfirm = savedHistory.length;
    await runtime.clearSearchHistory(['non-existent-sentinel']);
    expect(savedHistory).toHaveLength(countAfterConfirm);

    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    invokeMock.mockRejectedValueOnce(new Error('IO_ERR'));
    runtime.saveUserData('recentSearches', ['retry-me']);
    await Promise.resolve();
    await Promise.resolve();
    const countAfterFail = savedHistory.length;
    // Retrying the same value after failure MUST still hit IPC
    runtime.saveUserData('recentSearches', ['retry-me']);
    await Promise.resolve();
    expect(savedHistory.length).toBe(countAfterFail + 1);
    errSpy.mockRestore();
  });
});
