import { lazy, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useReducer, useRef, useState } from 'react';
import './home.css';
import ContinueHero from './ContinueHero';
import ForYouShelf from './ForYouShelf';
import MixOfTheDay from './MixOfTheDay';
import EmptyState from '../ui/EmptyState';
import { SkeletonTiles } from '../ui/Skeleton';
import { useTranslation } from 'react-i18next';
import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import useResizeObserver from '../../hooks/useResizeObserver';

import roundTo from '../../../../common/roundTo';

import MainContainer from '../MainContainer';
import LibraryWelcome from '../ui/LibraryWelcome';
import RecentlyAddedSongs from './RecentlyAddedSongs';
import RecentlyPlayedSongs from './RecentlyPlayedSongs';
import RecentlyPlayedArtists from './RecentlyPlayedArtists';
import MostLovedSongs from './MostLovedSongs';
import MostLovedArtists from './MostLovedArtists';
import { invalidateForYouCache } from '../../other/forYou';
import {
  createCoalescedLoader,
  parseDataUpdateBatch,
  planHomePageRefresh,
  type CoalescedLoader
} from '../../other/dataUpdateBatches';

const SONG_CARD_MIN_WIDTH = 176;
const ARTIST_WIDTH = 175;
const SHELF_PREFETCH_BUFFER = 5;

interface ShelfCache<TSong extends SongData | AudioInfo> {
  idsLoaded: boolean;
  ids: string[];
  requestedLimit: number;
  songs: TSong[];
  exhausted: boolean;
  artistIds: string[];
  requestedArtistLimit: number;
  artists: Artist[];
}

const createEmptyShelfCache = <TSong extends SongData | AudioInfo>(): ShelfCache<TSong> => ({
  idsLoaded: false,
  ids: [],
  requestedLimit: 0,
  songs: [],
  exhausted: false,
  artistIds: [],
  requestedArtistLimit: 0,
  artists: []
});

const resetShelfCache = <TSong extends SongData | AudioInfo>(cache: ShelfCache<TSong>) => {
  cache.idsLoaded = false;
  cache.ids = [];
  cache.requestedLimit = 0;
  cache.exhausted = false;
  cache.requestedArtistLimit = 0;
};

const extractUniqueArtistIds = (songs: readonly (SongData | AudioInfo)[]): string[] => {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const song of songs) {
    if (!song.artists) continue;
    for (const artist of song.artists) {
      if (artist.artistId && !seen.has(artist.artistId)) {
        seen.add(artist.artistId);
        out.push(artist.artistId);
      }
    }
  }
  return out;
};

const stringArraysEqual = (a: readonly string[], b: readonly string[]) =>
  a.length === b.length && a.every((item, i) => item === b[i]);

const computeWidthCounts = (width: number) => ({
  recentColumns: width >= 1200 ? 3 : width >= 600 ? 2 : 1,
  noOfRecentandLovedSongCards: Math.floor(width / SONG_CARD_MIN_WIDTH) || 5,
  noOfRecentandLovedArtists: Math.floor(width / ARTIST_WIDTH) || 5
});

const ErrorPrompt = lazy(() => import('../ErrorPrompt'));

interface HomePageReducer {
  latestSongs: (AudioInfo | null)[];
  recentlyPlayedSongs: SongData[];
  recentSongArtists: Artist[];
  mostLovedSongs: AudioInfo[];
  mostLovedArtists: Artist[];
}

type HomePageReducerActionTypes =
  | 'SONGS_DATA'
  | 'RECENTLY_PLAYED_SONGS_DATA'
  | 'RECENT_SONGS_ARTISTS'
  | 'MOST_LOVED_ARTISTS'
  | 'MOST_LOVED_SONGS';

const reducer = (
  state: HomePageReducer,
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  action: { type: HomePageReducerActionTypes; data?: any }
): HomePageReducer => {
  switch (action.type) {
    case 'SONGS_DATA':
      return {
        ...state,
        latestSongs: action.data
      };
    case 'RECENTLY_PLAYED_SONGS_DATA':
      return {
        ...state,
        recentlyPlayedSongs: action.data
      };
    case 'RECENT_SONGS_ARTISTS':
      return {
        ...state,
        recentSongArtists: action.data
      };
    case 'MOST_LOVED_SONGS':
      return {
        ...state,
        mostLovedSongs: action.data
      };
    case 'MOST_LOVED_ARTISTS':
      return {
        ...state,
        mostLovedArtists: action.data
      };
    default:
      return state;
  }
};

/** The shelves rise in on the first Home of a session only (PLAN/14 A13), never on a return. */
let homeVisited = false;

const HomePage = () => {
  const [isFirstHomeOfSession] = useState(() => {
    const first = !homeVisited;
    homeVisited = true;
    return first;
  });
  const { updateContextMenuData, changePromptMenuData, addNewNotifications } =
    useContext(AppUpdateContext);
  const { t } = useTranslation();

  const [content, dispatch] = useReducer(reducer, {
    latestSongs: [],
    recentlyPlayedSongs: [],
    recentSongArtists: [],
    mostLovedSongs: [],
    mostLovedArtists: []
  });

  const homeRef = useRef<HTMLDivElement>(null);
  const homeSize = useResizeObserver(homeRef);
  const [initialWidth, setInitialWidth] = useState(0);

  useLayoutEffect(() => {
    const measured = homeRef.current?.clientWidth ?? 0;
    if (measured > 0) setInitialWidth(measured);
  }, []);

  const effectiveWidth = homeSize.width > 0 ? homeSize.width : initialWidth;
  const { recentColumns, noOfRecentandLovedArtists, noOfRecentandLovedSongCards } = useMemo(
    () => computeWidthCounts(effectiveWidth),
    [effectiveWidth]
  );

  const effectiveWidthRef = useRef(effectiveWidth);
  effectiveWidthRef.current = effectiveWidth;

  const getLiveCounts = useCallback(() => {
    const liveWidth = effectiveWidthRef.current || homeRef.current?.clientWidth || 0;
    return computeWidthCounts(liveWidth);
  }, []);

  const recentCacheRef = useRef<ShelfCache<SongData>>(createEmptyShelfCache<SongData>());
  const lovedCacheRef = useRef<ShelfCache<AudioInfo>>(createEmptyShelfCache<AudioInfo>());

  const latestLoaderRef = useRef<CoalescedLoader | null>(null);
  const recentLoaderRef = useRef<CoalescedLoader | null>(null);
  const lovedLoaderRef = useRef<CoalescedLoader | null>(null);
  const recentArtistsLoaderRef = useRef<CoalescedLoader | null>(null);
  const lovedArtistsLoaderRef = useRef<CoalescedLoader | null>(null);

  const fetchLatestSongs = useCallback(() => {
    latestLoaderRef.current?.restart();
  }, []);

  useEffect(() => {
    const latestLoader = createCoalescedLoader(async (isCurrent) => {
      const audioData = await window.api.audioLibraryControls.getAllSongs(
        'dateAddedAscending',
        undefined,
        {
          start: 0,
          end: 9 // Three rows of up to three tracks. Resize only changes the visible slice.
        }
      );
      if (!isCurrent()) return;
      if (!audioData || audioData.data.length === 0) {
        dispatch({ type: 'SONGS_DATA', data: [null] });
        return;
      }
      dispatch({ type: 'SONGS_DATA', data: audioData.data });
    });

    const recentArtistsLoader = createCoalescedLoader(async (isCurrent) => {
      const cache = recentCacheRef.current;
      const artistIds = cache.artistIds;
      const neededArtists = getLiveCounts().noOfRecentandLovedArtists;
      if (artistIds.length === 0) {
        cache.artists = [];
        cache.requestedArtistLimit = neededArtists;
        if (isCurrent()) dispatch({ type: 'RECENT_SONGS_ARTISTS', data: [] });
        return;
      }
      if (
        neededArtists <= cache.requestedArtistLimit &&
        cache.artists.length >= Math.min(neededArtists, artistIds.length)
      ) {
        return;
      }
      const res = await window.api.artistsData.getArtistData(
        artistIds,
        undefined,
        undefined,
        neededArtists
      );
      if (isCurrent() && Array.isArray(res)) {
        cache.artists = res;
        cache.requestedArtistLimit = neededArtists;
        dispatch({ type: 'RECENT_SONGS_ARTISTS', data: res });
      }
    });

    const lovedArtistsLoader = createCoalescedLoader(async (isCurrent) => {
      const cache = lovedCacheRef.current;
      const artistIds = cache.artistIds;
      const neededArtists = getLiveCounts().noOfRecentandLovedArtists;
      if (artistIds.length === 0) {
        cache.artists = [];
        cache.requestedArtistLimit = neededArtists;
        if (isCurrent()) dispatch({ type: 'MOST_LOVED_ARTISTS', data: [] });
        return;
      }
      if (
        neededArtists <= cache.requestedArtistLimit &&
        cache.artists.length >= Math.min(neededArtists, artistIds.length)
      ) {
        return;
      }
      const res = await window.api.artistsData.getArtistData(
        artistIds,
        undefined,
        undefined,
        neededArtists
      );
      if (isCurrent() && Array.isArray(res)) {
        cache.artists = res;
        cache.requestedArtistLimit = neededArtists;
        dispatch({ type: 'MOST_LOVED_ARTISTS', data: res });
      }
    });

    const recentLoader = createCoalescedLoader(async (isCurrent) => {
      const cache = recentCacheRef.current;
      if (!cache.idsLoaded) {
        const recentSongs = await window.api.playlistsData.getPlaylistData(['History']);
        if (!isCurrent() || !Array.isArray(recentSongs)) return;
        const songIds = recentSongs[0]?.songs ?? [];
        cache.idsLoaded = true;
        cache.ids = Array.isArray(songIds) ? songIds : [];
        if (cache.ids.length === 0) {
          cache.songs = [];
          cache.requestedLimit = getLiveCounts().noOfRecentandLovedSongCards + SHELF_PREFETCH_BUFFER;
          cache.exhausted = true;
          cache.artistIds = [];
          cache.artists = [];
          cache.requestedArtistLimit = 0;
          recentArtistsLoader.invalidate();
          dispatch({ type: 'RECENTLY_PLAYED_SONGS_DATA', data: [] });
          dispatch({ type: 'RECENT_SONGS_ARTISTS', data: [] });
          return;
        }
      }

      const neededSongs = getLiveCounts().noOfRecentandLovedSongCards + SHELF_PREFETCH_BUFFER;
      if (cache.ids.length === 0 || cache.exhausted || neededSongs <= cache.requestedLimit) {
        return;
      }

      const res = await window.api.audioLibraryControls.getSongInfo(
        cache.ids,
        undefined,
        undefined,
        neededSongs,
        true
      );
      if (!isCurrent() || !Array.isArray(res)) return;
      cache.songs = res;
      cache.requestedLimit = neededSongs;
      cache.exhausted = res.length < neededSongs || res.length >= cache.ids.length;
      const nextArtistIds = extractUniqueArtistIds(res);
      const artistsChanged = !stringArraysEqual(nextArtistIds, cache.artistIds);
      cache.artistIds = nextArtistIds;
      if (artistsChanged) cache.requestedArtistLimit = 0;

      dispatch({ type: 'RECENTLY_PLAYED_SONGS_DATA', data: res });
      if (nextArtistIds.length === 0) {
        cache.artists = [];
        cache.requestedArtistLimit = 0;
        recentArtistsLoader.invalidate();
        dispatch({ type: 'RECENT_SONGS_ARTISTS', data: [] });
      } else if (
        artistsChanged ||
        getLiveCounts().noOfRecentandLovedArtists > cache.requestedArtistLimit
      ) {
        recentArtistsLoader.restart();
      }
    });

    // ? Most loved songs are fetched after the user have made at least one favorite song from the library.
    const lovedLoader = createCoalescedLoader(async (isCurrent) => {
      const cache = lovedCacheRef.current;
      if (!cache.idsLoaded) {
        const res = await window.api.playlistsData.getPlaylistData(['Favorites']);
        if (!isCurrent() || !Array.isArray(res)) return;
        const songIds = res[0]?.songs ?? [];
        cache.idsLoaded = true;
        cache.ids = Array.isArray(songIds) ? songIds : [];
        if (cache.ids.length === 0) {
          cache.songs = [];
          cache.requestedLimit = getLiveCounts().noOfRecentandLovedSongCards + SHELF_PREFETCH_BUFFER;
          cache.exhausted = true;
          cache.artistIds = [];
          cache.artists = [];
          cache.requestedArtistLimit = 0;
          lovedArtistsLoader.invalidate();
          dispatch({ type: 'MOST_LOVED_SONGS', data: [] });
          dispatch({ type: 'MOST_LOVED_ARTISTS', data: [] });
          return;
        }
      }

      const neededSongs = getLiveCounts().noOfRecentandLovedSongCards + SHELF_PREFETCH_BUFFER;
      if (cache.ids.length === 0 || cache.exhausted || neededSongs <= cache.requestedLimit) {
        return;
      }

      const lovedSongs = await window.api.audioLibraryControls.getSongInfo(
        cache.ids,
        'allTimeMostListened',
        undefined,
        neededSongs,
        true
      );
      if (!isCurrent() || !Array.isArray(lovedSongs)) return;
      cache.songs = lovedSongs;
      cache.requestedLimit = neededSongs;
      cache.exhausted = lovedSongs.length < neededSongs || lovedSongs.length >= cache.ids.length;
      const nextArtistIds = extractUniqueArtistIds(lovedSongs);
      const artistsChanged = !stringArraysEqual(nextArtistIds, cache.artistIds);
      cache.artistIds = nextArtistIds;
      if (artistsChanged) cache.requestedArtistLimit = 0;

      dispatch({ type: 'MOST_LOVED_SONGS', data: lovedSongs });
      if (nextArtistIds.length === 0) {
        cache.artists = [];
        cache.requestedArtistLimit = 0;
        lovedArtistsLoader.invalidate();
        dispatch({ type: 'MOST_LOVED_ARTISTS', data: [] });
      } else if (
        artistsChanged ||
        getLiveCounts().noOfRecentandLovedArtists > cache.requestedArtistLimit
      ) {
        lovedArtistsLoader.restart();
      }
    });

    latestLoaderRef.current = latestLoader;
    recentLoaderRef.current = recentLoader;
    lovedLoaderRef.current = lovedLoader;
    recentArtistsLoaderRef.current = recentArtistsLoader;
    lovedArtistsLoaderRef.current = lovedArtistsLoader;

    latestLoader.restart();
    recentLoader.restart();
    lovedLoader.restart();

    const manageDataUpdatesInHomePage = (e: Event) => {
      if ('detail' in e) {
        const dataEvents = (e as DetailAvailableEvent<DataUpdateEvent[]>).detail;
        const batch = parseDataUpdateBatch(dataEvents);
        const plan = planHomePageRefresh(batch);
        if (batch.songsStructural || batch.songListening || batch.songLikes || batch.blacklist) {
          invalidateForYouCache();
        }
        if (plan.latest) latestLoader.trigger();
        if (plan.recent) {
          recentArtistsLoader.invalidate();
          resetShelfCache(recentCacheRef.current);
          recentLoader.trigger();
        } else if (plan.recentArtistsOnly) {
          recentCacheRef.current.requestedArtistLimit = 0;
          recentArtistsLoader.trigger();
        }
        if (plan.loved) {
          lovedArtistsLoader.invalidate();
          resetShelfCache(lovedCacheRef.current);
          lovedLoader.trigger();
        } else if (plan.lovedArtistsOnly) {
          lovedCacheRef.current.requestedArtistLimit = 0;
          lovedArtistsLoader.trigger();
        }
      }
    };

    document.addEventListener('app/dataUpdates', manageDataUpdatesInHomePage);
    return () => {
      latestLoader.dispose();
      recentLoader.dispose();
      lovedLoader.dispose();
      recentArtistsLoader.dispose();
      lovedArtistsLoader.dispose();
      document.removeEventListener('app/dataUpdates', manageDataUpdatesInHomePage);
    };
  }, [getLiveCounts]);

  // Top up only when the container widens past the fetched prefix; shrinking triggers zero IPC.
  // Combine song & artist checks so widening never fires a redundant artist fetch before songs arrive.
  useEffect(() => {
    const neededSongs = noOfRecentandLovedSongCards + SHELF_PREFETCH_BUFFER;

    const recentCache = recentCacheRef.current;
    if (recentCache.idsLoaded && !recentCache.exhausted && neededSongs > recentCache.requestedLimit) {
      recentLoaderRef.current?.trigger();
    } else if (
      recentCache.artistIds.length > 0 &&
      noOfRecentandLovedArtists > recentCache.requestedArtistLimit &&
      recentCache.artists.length < recentCache.artistIds.length
    ) {
      recentArtistsLoaderRef.current?.trigger();
    }

    const lovedCache = lovedCacheRef.current;
    if (lovedCache.idsLoaded && !lovedCache.exhausted && neededSongs > lovedCache.requestedLimit) {
      lovedLoaderRef.current?.trigger();
    } else if (
      lovedCache.artistIds.length > 0 &&
      noOfRecentandLovedArtists > lovedCache.requestedArtistLimit &&
      lovedCache.artists.length < lovedCache.artistIds.length
    ) {
      lovedArtistsLoaderRef.current?.trigger();
    }
  }, [noOfRecentandLovedSongCards, noOfRecentandLovedArtists]);

  const homePageContextMenus: ContextMenuItem[] = useMemo(
    () =>
      window.api.properties.isInDevelopment
        ? [
            {
              label: 'Alert Error',
              iconName: 'report',
              handlerFunction: () =>
                changePromptMenuData(
                  true,
                  <ErrorPrompt
                    reason="JUST_FOR_FUN"
                    message={
                      <>
                        This prompt is used to develop the prompt menu. Instead of clicking doing
                        something that will open a prompt and also result in consequences, this
                        approach is much better because nothing will change when opening this
                        prompt.
                      </>
                    }
                    showSendFeedbackBtn
                  />,
                  'error-alert-prompt'
                )
            },
            {
              label: 'Show Notification',
              iconName: 'notifications_active',
              handlerFunction: () => {
                const duration = Math.random() * 10000;
                addNewNotifications([
                  {
                    id: duration.toString(),
                    duration: 5 * 60 * 1000,
                    // duration,
                    content: `This is a notification with a number ${roundTo(Math.random(), 2)}`,
                    iconName: 'notifications_active',
                    type: 'WITH_PROGRESS_BAR'
                  }
                ]);
              }
            }
          ]
        : [],
    [changePromptMenuData, addNewNotifications]
  );

  return (
    <MainContainer
      className={`home-page relative !h-full overflow-y-auto [scrollbar-gutter:stable] ${
        isFirstHomeOfSession ? 'home-stagger' : ''
      }`}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        if (homePageContextMenus.length > 0)
          updateContextMenuData(true, homePageContextMenus, e.pageX, e.pageY);
      }}
      ref={homeRef}
    >
      <>
        {content.latestSongs[0] != null && (
          <>
            <div className="today-row mb-8 mr-4 flex shrink-0 gap-5">
              <ContinueHero lastPlayed={content.recentlyPlayedSongs[0]} />
              <MixOfTheDay />
            </div>
            <ForYouShelf noOfVisibleSongs={noOfRecentandLovedSongCards} />
            <RecentlyAddedSongs
              latestSongs={content.latestSongs as AudioInfo[]}
              columns={recentColumns}
            />
            <RecentlyPlayedSongs
              recentlyPlayedSongs={content.recentlyPlayedSongs.slice(
                0,
                noOfRecentandLovedSongCards
              )}
              noOfVisibleSongs={noOfRecentandLovedSongCards}
            />
            <MostLovedSongs
              mostLovedSongs={content.mostLovedSongs.slice(0, noOfRecentandLovedSongCards)}
              noOfVisibleSongs={noOfRecentandLovedSongCards}
            />
            <RecentlyPlayedArtists
              recentlyPlayedSongArtists={content.recentSongArtists.slice(
                0,
                noOfRecentandLovedArtists
              )}
              noOfVisibleArtists={noOfRecentandLovedArtists}
            />
            <MostLovedArtists
              mostLovedArtists={content.mostLovedArtists.slice(0, noOfRecentandLovedArtists)}
              noOfVisibleArtists={noOfRecentandLovedArtists}
            />
          </>
        )}

        {content.latestSongs[0] === null && (
          <LibraryWelcome onImported={fetchLatestSongs} />
        )}
        {content.recentlyPlayedSongs.length === 0 && content.latestSongs.length === 0 && (
          <div className="no-songs-container w-full pr-4 pt-2">
            <SkeletonTiles count={6} />
          </div>
        )}
        {content.latestSongs[0] != null && content.recentlyPlayedSongs.length === 0 && (
          <EmptyState
            className="no-songs-container py-10"
            iconName="headphones"
            title={t('homePage.listenMoreToShowMetrics')}
          />
        )}
      </>
    </MainContainer>
  );
};

export default HomePage;
