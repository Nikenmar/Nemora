import { lazy, useCallback, useContext, useEffect, useMemo, useReducer, useRef, useState } from 'react';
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
import {
  createCoalescedLoader,
  parseDataUpdateBatch,
  planHomePageRefresh,
  type CoalescedLoader
} from '../../other/dataUpdateBatches';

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

  const SONG_CARD_MIN_WIDTH = 176;
  const ARTIST_WIDTH = 175;

  const homeRef = useRef<HTMLDivElement>(null);
  const homeSize = useResizeObserver(homeRef);
  const { recentColumns, noOfRecentandLovedArtists, noOfRecentandLovedSongCards } =
    useMemo(() => {
      const { width } = homeSize;

      return {
        recentColumns: width >= 1200 ? 3 : width >= 600 ? 2 : 1,
        noOfRecentandLovedSongCards: Math.floor(width / SONG_CARD_MIN_WIDTH) || 5,
        noOfRecentandLovedArtists: Math.floor(width / ARTIST_WIDTH) || 5
      };
    }, [homeSize]);

  const recentCardsCountRef = useRef(noOfRecentandLovedSongCards);
  recentCardsCountRef.current = noOfRecentandLovedSongCards;
  const recentArtistsCountRef = useRef(noOfRecentandLovedArtists);
  recentArtistsCountRef.current = noOfRecentandLovedArtists;
  const recentlyPlayedRef = useRef(content.recentlyPlayedSongs);
  recentlyPlayedRef.current = content.recentlyPlayedSongs;
  const mostLovedRef = useRef(content.mostLovedSongs);
  mostLovedRef.current = content.mostLovedSongs;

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
      const songs = recentlyPlayedRef.current;
      const artistIds = [
        ...new Set(
          songs
            .map((song) => (song.artists ? song.artists.map((artist) => artist.artistId) : []))
            .flat()
        )
      ];
      if (artistIds.length === 0) {
        if (isCurrent()) dispatch({ type: 'RECENT_SONGS_ARTISTS', data: [] });
        return;
      }
      const res = await window.api.artistsData.getArtistData(
        artistIds,
        undefined,
        undefined,
        recentArtistsCountRef.current
      );
      if (isCurrent() && Array.isArray(res)) {
        dispatch({ type: 'RECENT_SONGS_ARTISTS', data: res });
      }
    });

    const lovedArtistsLoader = createCoalescedLoader(async (isCurrent) => {
      const songs = mostLovedRef.current;
      const artistIds = [
        ...new Set(
          songs
            .map((song) => (song.artists ? song.artists.map((artist) => artist.artistId) : []))
            .flat()
        )
      ];
      if (artistIds.length === 0) {
        if (isCurrent()) dispatch({ type: 'MOST_LOVED_ARTISTS', data: [] });
        return;
      }
      const res = await window.api.artistsData.getArtistData(
        artistIds,
        undefined,
        undefined,
        recentArtistsCountRef.current
      );
      if (isCurrent() && Array.isArray(res)) {
        dispatch({ type: 'MOST_LOVED_ARTISTS', data: res });
      }
    });

    const recentLoader = createCoalescedLoader(async (isCurrent) => {
      const recentSongs = await window.api.playlistsData.getPlaylistData(['History']);
      if (!isCurrent()) return;
      if (!Array.isArray(recentSongs)) return;
      const songIds = recentSongs[0]?.songs;
      if (!Array.isArray(songIds) || songIds.length === 0) {
        recentlyPlayedRef.current = [];
        dispatch({ type: 'RECENTLY_PLAYED_SONGS_DATA', data: [] });
        recentArtistsLoader.restart();
        return;
      }
      const res = await window.api.audioLibraryControls.getSongInfo(
        songIds,
        undefined,
        undefined,
        recentCardsCountRef.current + 5,
        true
      );
      if (!isCurrent() || !Array.isArray(res)) return;
      recentlyPlayedRef.current = res;
      dispatch({ type: 'RECENTLY_PLAYED_SONGS_DATA', data: res });
      if (res.length === 0) recentArtistsLoader.restart();
    });

    // ? Most loved songs are fetched after the user have made at least one favorite song from the library.
    const lovedLoader = createCoalescedLoader(async (isCurrent) => {
      const res = await window.api.playlistsData.getPlaylistData(['Favorites']);
      if (!isCurrent()) return;
      if (!Array.isArray(res)) return;
      const songIds = res[0]?.songs;
      if (!Array.isArray(songIds) || songIds.length === 0) {
        mostLovedRef.current = [];
        dispatch({ type: 'MOST_LOVED_SONGS', data: [] });
        lovedArtistsLoader.restart();
        return;
      }
      const lovedSongs = await window.api.audioLibraryControls.getSongInfo(
        songIds,
        'allTimeMostListened',
        undefined,
        recentCardsCountRef.current + 5,
        true
      );
      if (!isCurrent() || !Array.isArray(lovedSongs)) return;
      mostLovedRef.current = lovedSongs;
      dispatch({ type: 'MOST_LOVED_SONGS', data: lovedSongs });
      if (lovedSongs.length === 0) lovedArtistsLoader.restart();
    });

    latestLoaderRef.current = latestLoader;
    recentLoaderRef.current = recentLoader;
    lovedLoaderRef.current = lovedLoader;
    recentArtistsLoaderRef.current = recentArtistsLoader;
    lovedArtistsLoaderRef.current = lovedArtistsLoader;

    latestLoader.restart();

    const manageDataUpdatesInHomePage = (e: Event) => {
      if ('detail' in e) {
        const dataEvents = (e as DetailAvailableEvent<DataUpdateEvent[]>).detail;
        const plan = planHomePageRefresh(parseDataUpdateBatch(dataEvents));
        if (plan.latest) latestLoader.trigger();
        if (plan.recent) recentLoader.trigger();
        if (plan.loved) lovedLoader.trigger();
        if (plan.recentArtistsOnly) recentArtistsLoader.trigger();
        if (plan.lovedArtistsOnly) lovedArtistsLoader.trigger();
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
  }, []);

  useEffect(() => {
    recentLoaderRef.current?.restart();
    lovedLoaderRef.current?.restart();
  }, [noOfRecentandLovedSongCards]);

  useEffect(() => {
    recentArtistsLoaderRef.current?.restart();
  }, [content.recentlyPlayedSongs, noOfRecentandLovedArtists]);

  useEffect(() => {
    lovedArtistsLoaderRef.current?.restart();
  }, [content.mostLovedSongs, noOfRecentandLovedArtists]);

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
              recentlyPlayedSongArtists={content.recentSongArtists}
              noOfVisibleArtists={noOfRecentandLovedArtists}
            />
            <MostLovedArtists
              mostLovedArtists={content.mostLovedArtists}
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
