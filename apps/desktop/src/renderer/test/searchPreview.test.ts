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

let mockWidth = 900;
vi.mock('../src/hooks/useResizeObserver', () => ({
  default: () => ({ width: mockWidth, height: 800 })
}));

vi.mock('../src/components/SongsPage/Song', () => ({
  default: ({
    songId,
    title,
    onPlayClick
  }: {
    songId: string;
    title: string;
    onPlayClick?: (id: string) => void;
  }) =>
    createElement('div', { className: 'song-row', 'data-song-id': songId }, [
      createElement('span', { key: 't', className: 'song-title' }, title),
      createElement(
        'button',
        { key: 'p', className: 'play-btn', onClick: () => onPlayClick?.(songId) },
        'play'
      )
    ])
}));

vi.mock('../src/components/ArtistPage/Artist', () => ({
  Artist: ({ artistId, name }: { artistId: string; name: string }) =>
    createElement('div', { className: 'artist-card', 'data-artist-id': artistId }, name)
}));

vi.mock('../src/components/SearchPage/Result_Containers/LyricsSearchResultsContainer', () => ({
  default: () => null
}));

vi.mock('../src/components/SearchPage/SearchStartPlaceholder', () => ({
  default: () => null
}));

import SearchPage from '../src/components/SearchPage/SearchPage';
import { AppUpdateContext, type AppUpdateContextType } from '../src/contexts/AppUpdateContext';
import { createPlaybackIntent } from '../src/other/playbackIntent';
import { store } from '../src/store';

type Deferred<T> = ReturnType<typeof Promise.withResolvers<T>>;

const makeSong = (i: number): SongData => ({
  songId: `song-${i}`,
  title: `Alpha ${i}`,
  duration: 180,
  path: `/music/${i}.flac`,
  artworkPaths: { isDefaultArtwork: true, artworkPath: '', optimizedArtworkPath: '' },
  isAFavorite: false,
  isBlacklisted: false,
  isArtworkAvailable: false,
  addedDate: 0,
  createdDate: 0,
  modifiedDate: 0
});

const makeArtist = (i: number): Artist => ({
  artistId: `artist-${i}`,
  name: `Artist ${i}`,
  songs: [{ songId: `song-${i}`, title: `Alpha ${i}` }],
  artworkPaths: { isDefaultArtwork: true, artworkPath: '', optimizedArtworkPath: '' },
  isAFavorite: false
});

describe('D3: SearchPage preview payload, totals, width top-up, and S1 key-backed play', () => {
  let host: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    mockWidth = 900; // floor(900/175) = 5 artists
    host = document.createElement('div');
    root = createRoot(host);
    store.setState((s) => ({
      ...s,
      currentlyActivePage: { pageTitle: 'Search', data: { keyword: 'a' } }
    }));
  });

  afterEach(() => {
    act(() => root.unmount());
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it('uses searchPreview with true totals, shows Show All without truncated array, plays via compact keys with S1 guard, and tops up only on widen', async () => {
    const legacySearch = vi.fn();
    const searchPreview = vi.fn(
      async (
        _filter: SearchFilters,
        _query: string,
        limits: SearchPreviewLimits,
        _updateHistory?: boolean
      ): Promise<SearchResult> => ({
        songs: Array.from({ length: Math.min(limits.songs, 5) }, (_, i) => makeSong(i)),
        artists: Array.from({ length: limits.artists }, (_, i) => makeArtist(i)),
        albums: [],
        playlists: [],
        genres: [],
        totals: { songs: 1_597, artists: 333, albums: 0, playlists: 0, genres: 0 },
        availableResults: [],
        didYouMean: null,
        revision: 1
      })
    );
    const deferredKeys: Deferred<OrderedSongKeys> = Promise.withResolvers();
    const getSearchSongKeys = vi.fn(() => deferredKeys.promise);

    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      search: {
        search: legacySearch,
        searchPreview,
        getSearchSongKeys,
        cancelPendingSearchHistory: vi.fn()
      }
    });

    const playbackIntent = createPlaybackIntent();
    const changeCurrentActivePage = vi.fn();
    const createQueue = vi.fn();
    const playSong = vi.fn();

    const ctx = {
      playbackIntent,
      changeCurrentActivePage,
      createQueue,
      playSong,
      updateCurrentlyActivePageData: vi.fn(),
      toggleMultipleSelections: vi.fn(),
      updateQueueData: vi.fn(),
      addNewNotifications: vi.fn()
    } as unknown as AppUpdateContextType;

    act(() => {
      root.render(createElement(AppUpdateContext.Provider, { value: ctx }, createElement(SearchPage)));
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(260);
      await Promise.resolve();
    });

    expect(legacySearch).not.toHaveBeenCalled();
    expect(searchPreview).toHaveBeenCalledTimes(1);
    expect(searchPreview.mock.calls[0][2]).toEqual({
      songs: 5,
      artists: 5,
      albums: 4,
      playlists: 5,
      genres: 3
    });
    expect(searchPreview.mock.calls[0][3]).toBe(true);

    // True full totals are rendered even though only 5 songs & 5 artists arrived!
    expect(host.textContent).toContain('"count":1597');
    expect(host.textContent).toContain('"count":333');

    // "Show all" navigates with query+filter only (never passing truncated preview array!)
    const showAllBtns = host.querySelectorAll('.show-all-btn') as NodeListOf<HTMLButtonElement>;
    expect(showAllBtns.length).toBeGreaterThanOrEqual(2);
    act(() => showAllBtns[0].click());
    expect(changeCurrentActivePage).toHaveBeenCalledWith('AllSearchResults', {
      searchQuery: 'a',
      searchFilter: 'Songs'
    });

    // Clicking a preview song reserves S1 intent before awaiting getSearchSongKeys
    const playBtn = host.querySelector('[data-song-id="song-2"] .play-btn') as HTMLButtonElement;
    act(() => playBtn.click());
    expect(getSearchSongKeys).toHaveBeenCalledWith('All', 'a');

    // Supersede intent before keys resolve -> stale click does not mutate queue
    playbackIntent.begin();
    await act(async () => {
      deferredKeys.resolve({
        revision: 1,
        total: 1_597,
        start: 0,
        end: 1_597,
        ids: Array.from({ length: 1_597 }, (_, i) => `song-${i}`),
        blockedIndices: [0]
      });
      await Promise.resolve();
    });
    expect(createQueue).not.toHaveBeenCalled();
    expect(playSong).not.toHaveBeenCalled();

    // Fresh click builds full queue excluding blocked index 0 and plays song-2
    getSearchSongKeys.mockResolvedValueOnce({
      revision: 1,
      total: 1_597,
      start: 0,
      end: 1_597,
      ids: Array.from({ length: 1_597 }, (_, i) => `song-${i}`),
      blockedIndices: [0]
    });
    await act(async () => {
      playBtn.click();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(createQueue).toHaveBeenCalledTimes(1);
    expect((createQueue.mock.calls[0][0] as string[])).toHaveLength(1_596);
    expect((createQueue.mock.calls[0][0] as string[])).not.toContain('song-0');
    expect(playSong).toHaveBeenCalledWith('song-2', true);

    // Narrowing viewport (900 -> 600) triggers ZERO extra requests
    searchPreview.mockClear();
    mockWidth = 600;
    await act(async () => {
      root.render(createElement(AppUpdateContext.Provider, { value: ctx }, createElement(SearchPage)));
      await Promise.resolve();
    });
    expect(searchPreview).not.toHaveBeenCalled();

    // Widening viewport (600 -> 1600 -> 9 artists) tops up with updateHistory = false!
    mockWidth = 1600;
    await act(async () => {
      root.render(createElement(AppUpdateContext.Provider, { value: ctx }, createElement(SearchPage)));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(searchPreview).toHaveBeenCalledTimes(1);
    expect(searchPreview.mock.calls[0][2].artists).toBe(9);
    expect(searchPreview.mock.calls[0][3]).toBe(false);
  });
});
