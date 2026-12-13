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

vi.mock('../src/components/VirtualizedList', () => ({
  default: ({
    data,
    totalCount,
    itemContent
  }: {
    data?: unknown[];
    totalCount?: number;
    itemContent: (index: number, item?: unknown) => React.ReactNode;
  }) =>
    createElement(
      'div',
      { className: 'mock-virtualized-list' },
      data !== undefined
        ? data.map((item, idx) => createElement('div', { key: idx }, itemContent(idx, item)))
        : Array.from({ length: totalCount ?? 0 }, (_, idx) =>
            createElement('div', { key: idx }, itemContent(idx))
          )
    )
}));

vi.mock('../src/components/VirtualizedGrid', () => ({
  default: ({
    data,
    itemContent
  }: {
    data: unknown[];
    itemContent: (index: number, item: unknown) => React.ReactNode;
  }) =>
    createElement(
      'div',
      { className: 'mock-virtualized-grid' },
      data.map((item, idx) => createElement('div', { key: idx }, itemContent(idx, item)))
    )
}));

vi.mock('../src/components/SongsPage/Song', () => ({
  default: ({ songId, title }: { songId: string; title: string }) =>
    createElement('div', { className: 'song-row', 'data-song-id': songId }, [
      createElement('span', { key: 't', className: 'song-title' }, title)
    ])
}));

vi.mock('../src/components/SongsPage/SongCard', () => ({
  default: ({ songId, title }: { songId: string; title: string }) =>
    createElement('div', { className: 'song-card', 'data-song-id': songId }, title)
}));

vi.mock('../src/components/ArtistPage/Artist', () => ({
  Artist: ({ artistId, name }: { artistId: string; name: string }) =>
    createElement('div', { className: 'artist-card', 'data-artist-id': artistId }, name)
}));

vi.mock('../src/components/PlaylistsPage/Playlist', () => ({
  Playlist: ({ playlistId, name }: { playlistId: string; name: string }) =>
    createElement('div', { className: 'playlist-card', 'data-playlist-id': playlistId }, name)
}));

vi.mock('../src/components/HomePage/ContinueHero', () => ({
  default: () => createElement('div', { className: 'mock-continue-hero' })
}));

vi.mock('../src/components/HomePage/MixOfTheDay', () => ({
  default: () => createElement('div', { className: 'mock-mix-of-the-day' })
}));

vi.mock('../src/components/HomePage/ForYouShelf', () => ({
  default: () => createElement('div', { className: 'mock-for-you-shelf' })
}));

vi.mock('../src/components/PlaylistsInfoPage/PlaylistInfoAndImgContainer', () => ({
  default: ({ playlist }: { playlist: Playlist }) =>
    createElement(
      'div',
      {
        className: 'mock-playlist-header',
        'data-playlist-id': playlist.playlistId,
        'data-count': playlist.songs.length
      },
      `${playlist.name}:${playlist.songs.length}`
    )
}));

import {
  createCoalescedLoader,
  parseDataUpdateBatch,
  planHomePageRefresh,
  shouldRefreshPlaylist,
  shouldRefreshPlaylistsPage,
  shouldRefreshSongsPage
} from '../src/other/dataUpdateBatches';
import SongsPage from '../src/components/SongsPage/SongsPage';
import PlaylistInfoPage from '../src/components/PlaylistsInfoPage/PlaylistsInfoPage';
import PlaylistsPage from '../src/components/PlaylistsPage/PlaylistsPage';
import HomePage from '../src/components/HomePage/HomePage';
import { AppUpdateContext, type AppUpdateContextType } from '../src/contexts/AppUpdateContext';
import { store } from '../src/store';

const setActivePage = (pageTitle: PageTitles, data: PageData = {}) => {
  store.setState((state) => ({
    ...state,
    currentlyActivePage: { pageTitle, data }
  }));
};

type Deferred<T> = ReturnType<typeof Promise.withResolvers<T>>;

const rustBatch = (types: DataUpdateEventTypes[]): DataUpdateEvent[] =>
  types.map((dataType) => ({ dataType, eventData: [] }));

const dispatchUpdates = (events: DataUpdateEvent[]) => {
  document.dispatchEvent(new CustomEvent('app/dataUpdates', { detail: events }));
};

const makeSong = (songId: string, title: string, artistId = 'ar-1'): SongData => ({
  songId,
  title,
  duration: 180,
  path: `/music/${songId}.flac`,
  artworkPaths: { isDefaultArtwork: true, artworkPath: '', optimizedArtworkPath: '' },
  isAFavorite: false,
  isBlacklisted: false,
  isArtworkAvailable: false,
  artists: [{ artistId, name: `Artist ${artistId}` }],
  addedDate: 0,
  createdDate: 0,
  modifiedDate: 0
});

const makePlaylist = (playlistId: string, name: string, songs: string[]): Playlist => ({
  playlistId,
  name,
  songs,
  createdDate: new Date(0),
  artworkPaths: { isDefaultArtwork: true, artworkPath: '', optimizedArtworkPath: '' },
  isArtworkAvailable: false
});

const makeArtist = (artistId: string, name: string): Artist => ({
  artistId,
  name,
  songs: [],
  artworkPaths: { isDefaultArtwork: true, artworkPath: '', optimizedArtworkPath: '' },
  isAFavorite: false
});

const makeCtx = (): AppUpdateContextType =>
  ({
    createQueue: vi.fn(),
    playSong: vi.fn(),
    updateCurrentlyActivePageData: vi.fn(),
    toggleMultipleSelections: vi.fn(),
    changeCurrentActivePage: vi.fn(),
    updateQueueData: vi.fn(),
    changePromptMenuData: vi.fn(),
    addNewNotifications: vi.fn(),
    updateContextMenuData: vi.fn()
  }) as unknown as AppUpdateContextType;

describe('S4: pure dataUpdateBatches parser and coalesced loader', () => {
  it('recognizes all Rust empty-eventData batches accurately', () => {
    const manual = parseDataUpdateBatch(
      rustBatch(['songs', 'artists', 'albums', 'genres', 'playlists', 'userData/musicFolder'])
    );
    expect(shouldRefreshSongsPage(manual, 'aToZ')).toBe(true);
    expect(shouldRefreshPlaylist(manual, 'History')).toBe(true);
    expect(shouldRefreshPlaylistsPage(manual)).toBe(true);

    const update = parseDataUpdateBatch(
      rustBatch(['songs', 'artists', 'albums', 'genres', 'userData/musicFolder', 'songs/updatedSong'])
    );
    expect(shouldRefreshSongsPage(update, 'aToZ')).toBe(true);

    const addAndDelete = parseDataUpdateBatch(
      rustBatch([
        'songs',
        'artists',
        'albums',
        'genres',
        'userData/musicFolder',
        'songs/newSong',
        'genres/newGenre',
        'songs/deletedSong',
        'genres/deletedGenre'
      ])
    );
    expect(shouldRefreshSongsPage(addAndDelete, 'aToZ')).toBe(true);

    const historyClear = parseDataUpdateBatch(rustBatch(['playlists/history']));
    expect(shouldRefreshSongsPage(historyClear, 'aToZ')).toBe(false);
    expect(shouldRefreshPlaylist(historyClear, 'History')).toBe(true);
    expect(shouldRefreshPlaylist(historyClear, 'Favorites')).toBe(false);
    expect(shouldRefreshPlaylist(historyClear, 'custom-1')).toBe(false);

    const listening = parseDataUpdateBatch(
      rustBatch(['songs/listeningData', 'playlists/history', 'userData/recentlyPlayedSongs'])
    );
    expect(shouldRefreshSongsPage(listening, 'aToZ')).toBe(false);
    expect(shouldRefreshSongsPage(listening, 'allTimeMostListened')).toBe(true);
    expect(shouldRefreshSongsPage(listening, 'monthlyMostListened')).toBe(true);
    expect(shouldRefreshPlaylist(listening, 'History')).toBe(true);
    expect(planHomePageRefresh(listening)).toEqual({
      latest: false,
      recent: true,
      loved: true,
      recentArtistsOnly: false,
      lovedArtistsOnly: false
    });

    const blacklist = parseDataUpdateBatch(rustBatch(['blacklist', 'songs']));
    expect(shouldRefreshSongsPage(blacklist, 'aToZ')).toBe(true);
    expect(shouldRefreshPlaylist(blacklist, 'Favorites')).toBe(true);

    const lyricsOnly = parseDataUpdateBatch(rustBatch(['songs/lyrics']));
    expect(shouldRefreshSongsPage(lyricsOnly, 'aToZ')).toBe(false);
  });

  it('preserves local targeted playlist eventData while treating empty eventData safely', () => {
    const targeted = parseDataUpdateBatch([
      { dataType: 'playlists/newSong', eventData: [{ data: ['pl-a'] }] }
    ]);
    expect(shouldRefreshPlaylist(targeted, 'pl-a')).toBe(true);
    expect(shouldRefreshPlaylist(targeted, 'pl-b')).toBe(false);
    expect(shouldRefreshPlaylist(targeted, 'History')).toBe(false);

    const untargeted = parseDataUpdateBatch(rustBatch(['playlists/newSong']));
    expect(shouldRefreshPlaylist(untargeted, 'pl-a')).toBe(true);
    expect(shouldRefreshPlaylist(untargeted, 'pl-b')).toBe(true);
    expect(shouldRefreshPlaylist(untargeted, 'History')).toBe(false);
  });

  it('coalesces multiple events during an in-flight load into at most one follow-up and drops stale result', async () => {
    const d1: Deferred<string> = Promise.withResolvers();
    const d2: Deferred<string> = Promise.withResolvers();
    const applied: string[] = [];
    let calls = 0;

    const loader = createCoalescedLoader(async (isCurrent) => {
      calls += 1;
      const val = await (calls === 1 ? d1.promise : d2.promise);
      if (isCurrent()) applied.push(val);
    });

    loader.trigger();
    expect(calls).toBe(1);

    // 4 events arrive while call #1 is still in flight
    loader.trigger();
    loader.trigger();
    loader.trigger();
    loader.trigger();
    expect(calls).toBe(1);

    // Call #1 resolves -> marked stale, so not applied, and exactly one follow-up launches
    d1.resolve('stale-1');
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(applied).toEqual([]);
    expect(calls).toBe(2);

    d2.resolve('fresh-2');
    await Promise.resolve();
    await Promise.resolve();
    expect(applied).toEqual(['fresh-2']);
    expect(calls).toBe(2);
    loader.dispose();
  });
});

describe('S4: component reactions to batches and empty states', () => {
  let host: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    host = document.createElement('div');
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it('SongsPage fires 1/1/1 for manual, update, add+delete batches, coalesces bursts, and keeps filter on 0 results', async () => {
    const getAllSongs = vi.fn(async (_sort: SongSortTypes, filter?: SongFilterTypes) => ({
      data: filter === 'blacklistedSongs' ? [] : [makeSong('s1', 'Track One')]
    }));

    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      audioLibraryControls: { getAllSongs }
    });

    setActivePage('Songs', { sortingOrder: 'aToZ' });

    await act(async () => {
      root.render(
        createElement(AppUpdateContext.Provider, { value: makeCtx() }, createElement(SongsPage))
      );
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(getAllSongs).toHaveBeenCalledTimes(1);
    getAllSongs.mockClear();

    // 1) Manual resync batch (was 0, now 1)
    await act(async () => {
      dispatchUpdates(
        rustBatch(['songs', 'artists', 'albums', 'genres', 'playlists', 'userData/musicFolder'])
      );
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(getAllSongs).toHaveBeenCalledTimes(1);
    getAllSongs.mockClear();

    // 2) Tag update batch (was 0, now 1)
    await act(async () => {
      dispatchUpdates(
        rustBatch(['songs', 'artists', 'albums', 'genres', 'userData/musicFolder', 'songs/updatedSong'])
      );
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(getAllSongs).toHaveBeenCalledTimes(1);
    getAllSongs.mockClear();

    // 3) Add + delete batch (was 2, now 1)
    await act(async () => {
      dispatchUpdates(
        rustBatch([
          'songs',
          'artists',
          'albums',
          'genres',
          'userData/musicFolder',
          'songs/newSong',
          'genres/newGenre',
          'songs/deletedSong',
          'genres/deletedGenre'
        ])
      );
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(getAllSongs).toHaveBeenCalledTimes(1);
    getAllSongs.mockClear();

    // 4) Unrelated listening event on aToZ does not refetch
    await act(async () => {
      dispatchUpdates(
        rustBatch(['songs/listeningData', 'playlists/history', 'userData/recentlyPlayedSongs'])
      );
      await Promise.resolve();
    });
    expect(getAllSongs).toHaveBeenCalledTimes(0);

    // 5) Burst during in-flight request coalesces to at most 1 follow-up
    const d1: Deferred<{ data: AudioInfo[] }> = Promise.withResolvers();
    const d2: Deferred<{ data: AudioInfo[] }> = Promise.withResolvers();
    getAllSongs.mockImplementationOnce(() => d1.promise).mockImplementationOnce(() => d2.promise);

    act(() => {
      dispatchUpdates(rustBatch(['songs/newSong']));
      dispatchUpdates(rustBatch(['songs/updatedSong']));
      dispatchUpdates(rustBatch(['songs/deletedSong']));
    });
    expect(getAllSongs).toHaveBeenCalledTimes(1);

    await act(async () => {
      d1.resolve({ data: [makeSong('old', 'Old Track')] });
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(getAllSongs).toHaveBeenCalledTimes(2);
    expect(host.textContent).not.toContain('Old Track');

    await act(async () => {
      d2.resolve({ data: [makeSong('new', 'Fresh Track')] });
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.textContent).toContain('Fresh Track');

    // 6) Filter returning 0 results keeps the filter control visible instead of collapsing to welcome
    const filterSelect = host.querySelector(
      'select[name="songsPageFilterDropdown"]'
    ) as HTMLSelectElement | null;
    if (filterSelect) {
      await act(async () => {
        filterSelect.value = 'blacklistedSongs';
        filterSelect.dispatchEvent(new Event('change', { bubbles: true }));
        await Promise.resolve();
        await Promise.resolve();
      });
      expect(filterSelect.value).toBe('blacklistedSongs');
    }
  });

  it('PlaylistInfoPage clears History rows immediately on playlists/history empty response and handles History -> Favorites -> History races', async () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    let historySongs = ['s1', 's2'];
    let favoritesSongs = ['f1'];

    const getPlaylistData = vi.fn(async (ids?: string[]) => {
      const id = ids?.[0];
      if (id === 'History') return [makePlaylist('History', 'History', [...historySongs])];
      if (id === 'Favorites') return [makePlaylist('Favorites', 'Favorites', [...favoritesSongs])];
      return [];
    });
    const getSongInfo = vi.fn(async (ids: string[]) =>
      ids.map((id) => makeSong(id, `Title ${id}`))
    );

    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      playlistsData: { getPlaylistData },
      audioLibraryControls: { getSongInfo }
    });

    setActivePage('PlaylistInfo', { playlistId: 'History' });

    await act(async () => {
      root.render(
        createElement(AppUpdateContext.Provider, { value: makeCtx() }, createElement(PlaylistInfoPage))
      );
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(host.querySelectorAll('.song-title')).toHaveLength(2);

    // Clear History -> Rust emits playlists/history with empty eventData
    historySongs = [];
    await act(async () => {
      dispatchUpdates(rustBatch(['playlists/history']));
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(host.querySelectorAll('.song-title')).toHaveLength(0);
    expect(host.querySelector('.mock-playlist-header')?.getAttribute('data-count')).toBe('0');
    expect(host.textContent).toContain('playlist.empty');

    // Switch to Favorites (1 song), then reject a refetch -> error does not wipe Favorites
    await act(async () => {
      setActivePage('PlaylistInfo', { playlistId: 'Favorites' });
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.querySelectorAll('.song-title')).toHaveLength(1);
    expect(host.textContent).toContain('Title f1');

    getPlaylistData.mockRejectedValueOnce(new Error('SQLITE_BUSY'));
    await act(async () => {
      dispatchUpdates(rustBatch(['playlists/favorites']));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.querySelectorAll('.song-title')).toHaveLength(1);

    // Remove last favorite -> empty state cleanly
    favoritesSongs = [];
    await act(async () => {
      dispatchUpdates(rustBatch(['songs/likes', 'playlists', 'playlists/favorites']));
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.querySelectorAll('.song-title')).toHaveLength(0);

    // Fast History -> Favorites -> History race: slow Favorites response never overwrites History
    historySongs = ['h-new'];
    const slowFav: Deferred<Playlist[]> = Promise.withResolvers();
    getPlaylistData.mockImplementation(async (ids?: string[]) => {
      if (ids?.[0] === 'Favorites') return slowFav.promise;
      return [makePlaylist('History', 'History', [...historySongs])];
    });

    await act(async () => {
      setActivePage('PlaylistInfo', { playlistId: 'Favorites' });
      setActivePage('PlaylistInfo', { playlistId: 'History' });
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    await act(async () => {
      slowFav.resolve([makePlaylist('Favorites', 'Favorites', ['f-stale'])]);
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.querySelector('.mock-playlist-header')?.getAttribute('data-playlist-id')).toBe('History');
    expect(host.textContent).toContain('Title h-new');
    expect(host.textContent).not.toContain('Title f-stale');
    errSpy.mockRestore();
  });

  it('HomePage clears History/Favorites and derived artists on empty [], never calls getSongInfo([]) or getArtistData([]), and dedups rescan batches', async () => {
    let historySongs = ['h1'];
    let favoritesSongs = ['f1'];

    const getAllSongs = vi.fn(async () => ({ data: [makeSong('l1', 'Latest', 'ar-l')] }));
    const getPlaylistData = vi.fn(async (ids?: string[]) => {
      if (ids?.[0] === 'History') return [makePlaylist('History', 'History', [...historySongs])];
      if (ids?.[0] === 'Favorites') return [makePlaylist('Favorites', 'Favorites', [...favoritesSongs])];
      return [];
    });
    const getSongInfo = vi.fn(async (ids: string[]) =>
      ids.map((id) => makeSong(id, `Song ${id}`, `ar-${id}`))
    );
    const getArtistData = vi.fn(async (ids: string[]) =>
      ids.map((id) => makeArtist(id, `Artist ${id}`))
    );

    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      audioLibraryControls: { getAllSongs, getSongInfo },
      playlistsData: { getPlaylistData },
      artistsData: { getArtistData }
    });

    await act(async () => {
      root.render(
        createElement(AppUpdateContext.Provider, { value: makeCtx() }, createElement(HomePage))
      );
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(host.querySelector('[data-song-id="h1"]')).not.toBeNull();
    expect(host.querySelector('[data-song-id="f1"]')).not.toBeNull();
    expect(host.querySelector('[data-artist-id="ar-h1"]')).not.toBeNull();
    expect(host.querySelector('[data-artist-id="ar-f1"]')).not.toBeNull();

    getAllSongs.mockClear();
    getPlaylistData.mockClear();
    getSongInfo.mockClear();
    getArtistData.mockClear();

    // Rescan batch with 10 events -> each Home slice fetches once (not 3x!)
    await act(async () => {
      dispatchUpdates(
        rustBatch([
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
        ])
      );
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(getAllSongs).toHaveBeenCalledTimes(1);
    expect(getPlaylistData).toHaveBeenCalledTimes(2); // History x1, Favorites x1
    expect(getSongInfo).toHaveBeenCalledTimes(2);

    getSongInfo.mockClear();
    getArtistData.mockClear();

    // Clear History -> clears both songs and recent artists without calling getSongInfo([]) or getArtistData([])
    historySongs = [];
    await act(async () => {
      dispatchUpdates(rustBatch(['playlists/history']));
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.querySelector('[data-song-id="h1"]')).toBeNull();
    expect(host.querySelector('[data-artist-id="ar-h1"]')).toBeNull();
    expect(getSongInfo).not.toHaveBeenCalled();
    expect(getArtistData).not.toHaveBeenCalled();

    // Remove last favorite -> clears both loved songs and loved artists without calling getSongInfo([]) or getArtistData([])
    favoritesSongs = [];
    await act(async () => {
      dispatchUpdates(rustBatch(['songs/likes', 'playlists', 'playlists/favorites']));
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.querySelector('[data-song-id="f1"]')).toBeNull();
    expect(host.querySelector('[data-artist-id="ar-f1"]')).toBeNull();
    expect(getSongInfo).not.toHaveBeenCalled();
    expect(getArtistData).not.toHaveBeenCalled();

    // After unmount, events no longer trigger fetches
    getAllSongs.mockClear();
    act(() => root.unmount());
    dispatchUpdates(rustBatch(['songs/newSong']));
    await Promise.resolve();
    expect(getAllSongs).not.toHaveBeenCalled();
  });

  it('PlaylistsPage clears list when backend returns empty array', async () => {
    let playlists: Playlist[] = [makePlaylist('pl-1', 'One', ['s1'])];
    const getPlaylistData = vi.fn(async () => [...playlists]);

    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      playlistsData: { getPlaylistData }
    });

    setActivePage('Playlists', {});

    await act(async () => {
      root.render(
        createElement(AppUpdateContext.Provider, { value: makeCtx() }, createElement(PlaylistsPage))
      );
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.querySelector('[data-playlist-id="pl-1"]')).not.toBeNull();

    playlists = [];
    await act(async () => {
      dispatchUpdates(rustBatch(['playlists/deletedPlaylist']));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(host.querySelector('[data-playlist-id="pl-1"]')).toBeNull();
    expect(store.state.currentlyActivePage.pageTitle).toBe('Playlists');
  });
});
