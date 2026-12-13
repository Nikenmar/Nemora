 
import { useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import useResizeObserver from '../../hooks/useResizeObserver';
import i18n from '../../i18n';

import SearchResultsFilter, { type SearchResultFilter } from './SearchResultsFilter';
import MainContainer from '../MainContainer';
import GenreSearchResultsContainer from './Result_Containers/GenreSearchResultsContainer';
import PlaylistSearchResultsContainer from './Result_Containers/PlaylistSearchResultsContainer';
import AlbumSearchResultsContainer from './Result_Containers/AlbumSearchResultsContainer';
import SongSearchResultsContainer from './Result_Containers/SongSearchResultsContainer';
import LyricsSearchResultsContainer from './Result_Containers/LyricsSearchResultsContainer';
import MostRelevantSearchResultsContainer from './Result_Containers/MostRelevantSearchResultsContainer';
import ArtistsSearchResultsContainer from './Result_Containers/ArtistsSearchResultsContainer';
import NoSearchResultsContainer from './NoSearchResultsContainer';
import SearchStartPlaceholder from './SearchStartPlaceholder';
import { useStore } from '@tanstack/react-store';
import { store } from '@renderer/store';

const searchFilter: SearchResultFilter[] = [
  { label: i18n.t('searchPage.allFilter'), icon: 'select_all', value: 'All' },
  { label: i18n.t('common.song_other'), icon: 'music_note', value: 'Songs' },
  { label: i18n.t('common.album_other'), icon: 'people', value: 'Albums' },
  { label: i18n.t('common.artist_other'), icon: 'album', value: 'Artists' },
  {
    label: i18n.t('common.playlist_other'),
    icon: 'track_changes',
    value: 'Playlists'
  },
  { label: i18n.t('common.genre_other'), icon: 'queue_music', value: 'Genres' }
];
const ARTIST_WIDTH = 175;
const ALBUM_WIDTH = 210;
const PLAYLIST_WIDTH = 160;
const GENRE_WIDTH = 300;

const EMPTY_SEARCH_RESULTS: SearchResult = {
  albums: [],
  artists: [],
  songs: [],
  playlists: [],
  genres: [],
  availableResults: []
};

const SEARCH_UPDATE_TYPES = new Set<DataUpdateEvent['dataType']>([
  'songs',
  'artists',
  'albums',
  'playlists/newPlaylist',
  'playlists/deletedPlaylist',
  'genres/newGenre',
  'genres/deletedGenre',
  'blacklist/songBlacklist'
]);

type SearchStatus = 'idle' | 'loading' | 'ready' | 'error';

const SearchPage = () => {
  const currentlyActivePage = useStore(store, (state) => state.currentlyActivePage);

  const { updateCurrentlyActivePageData } = useContext(AppUpdateContext);
  const { t } = useTranslation();

  const [searchInput, setSearchInput] = useState(
    (currentlyActivePage?.data?.keyword as string) || ''
  );
  // The top bar writes the keyword into the page's data as the user types. Read as a string:
  // the page object is updated in place, so selecting it would miss the change.
  const pageKeyword = useStore(store, (state) => (state.currentlyActivePage?.data?.keyword as string) || '');
  useEffect(() => setSearchInput(pageKeyword), [pageKeyword]);

  const searchContainerRef = useRef(null);
  const { width } = useResizeObserver(searchContainerRef);

  const [searchResults, setSearchResults] = useState<SearchResult>(EMPTY_SEARCH_RESULTS);
  const [searchStatus, setSearchStatus] = useState<SearchStatus>(() =>
    ((currentlyActivePage?.data?.keyword as string) || '').trim() !== '' ? 'loading' : 'idle'
  );
  const [activeFilter, setActiveFilter] = useState('All' as SearchFilters);

  const { noOfArtists, noOfPlaylists, noOfAlbums, noOfGenres } = useMemo(() => {
    return {
      noOfPlaylists: Math.floor(width / PLAYLIST_WIDTH) || 4,
      noOfArtists: Math.floor(width / ARTIST_WIDTH) || 5,
      noOfAlbums: Math.floor(width / ALBUM_WIDTH) || 4,
      noOfGenres: Math.floor(width / GENRE_WIDTH) || 3
    };
  }, [width]);

  const changeActiveFilter = useCallback(
    (filterType: SearchFilters) => setActiveFilter(filterType),
    []
  );

  const filters = searchFilter.map((filter) => {
    return (
      <SearchResultsFilter
        key={filter.value}
        label={filter.label}
        icon={filter.icon}
        value={filter.value}
        isCurrentActiveFilter={filter.value === activeFilter}
        changeActiveFilter={changeActiveFilter}
      />
    );
  });

  const timeOutIdRef = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const latestRequestRef = useRef(0);

  const cancelPendingSearch = useCallback(() => {
    latestRequestRef.current += 1;
    if (timeOutIdRef.current !== undefined) {
      clearTimeout(timeOutIdRef.current);
      timeOutIdRef.current = undefined;
    }
    window.api.search.cancelPendingSearchHistory?.();
  }, []);

  const fetchSearchResults = useCallback(
    (updateHistory = true) => {
      cancelPendingSearch();
      const requestId = latestRequestRef.current;
      const query = searchInput;
      if (query.trim() === '') {
        setSearchResults(EMPTY_SEARCH_RESULTS);
        setSearchStatus('idle');
        return;
      }
      setSearchStatus('loading');
      timeOutIdRef.current = setTimeout(() => {
        timeOutIdRef.current = undefined;
        window.api.search
          .search(activeFilter, query, updateHistory)
          .then((results) => {
            if (latestRequestRef.current !== requestId) return;
            setSearchResults(results);
            setSearchStatus('ready');
          })
          .catch((err) => {
            if (latestRequestRef.current !== requestId) return;
            console.error(err);
            setSearchResults(EMPTY_SEARCH_RESULTS);
            setSearchStatus('error');
          });
      }, 250);
    },
    [activeFilter, cancelPendingSearch, searchInput]
  );

  useEffect(() => {
    fetchSearchResults(true);
    const manageSearchResultsUpdatesInSearchPage = (e: Event) => {
      if ('detail' in e) {
        const dataEvents = (e as DetailAvailableEvent<DataUpdateEvent[]>).detail;
        if (dataEvents.some((event) => SEARCH_UPDATE_TYPES.has(event.dataType))) {
          fetchSearchResults(false);
        }
      }
    };
    document.addEventListener('app/dataUpdates', manageSearchResultsUpdatesInSearchPage);
    return () => {
      cancelPendingSearch();
      document.removeEventListener('app/dataUpdates', manageSearchResultsUpdatesInSearchPage);
    };
  }, [cancelPendingSearch, fetchSearchResults]);

  // A recent search or a suggestion fills the top bar's field through the page's keyword.
  const updateSearchInput = useCallback(
    (input: string) => updateCurrentlyActivePageData((data) => ({ ...data, keyword: input })),
    [updateCurrentlyActivePageData]
  );

  return (
    <MainContainer className="!h-full !pb-0 [scrollbar-gutter:stable]" ref={searchContainerRef}>
      <div className="search-controls-container">
        {/* The query comes from the field in the top bar (TitleBar/TitleBarSearch). */}
        <div className="mb-4 mt-1 flex items-baseline gap-3">
          <h1 className="text-page font-semibold text-ink">{t('sideBar.search')}</h1>
          <span
            className="ms-icon cursor-help text-[18px] text-ink-dim"
            data-tooltip={t('searchPage.separateKeywords')}
            aria-label={t('searchPage.separateKeywords')}
          >
            help
          </span>
        </div>
        {/* SEARCH FILTERS */}
        <div className="search-filters-container mb-6">
          <ul className="flex flex-wrap items-center gap-2">{filters}</ul>
        </div>
      </div>
      <div className="search-results-container relative !h-full">
        {/* DID YOU MEAN (PLAN/20 D1): only typos matched; one click searches the spelling found */}
        {searchResults.didYouMean && (
          <p className="did-you-mean mb-4 text-body text-ink-dim">
            {t('searchPage.didYouMean')}{' '}
            <button
              type="button"
              className="rounded font-semibold text-accent underline-offset-2 outline-none hover:underline focus-visible:outline-2 focus-visible:outline-echo"
              onClick={() => updateSearchInput(searchResults.didYouMean ?? '')}
            >
              {searchResults.didYouMean}
            </button>
          </p>
        )}
        {/* MOST RELEVANT SEARCH RESULTS */}
        <MostRelevantSearchResultsContainer searchResults={searchResults} />
        {/* SONG SEARCH RESULTS */}
        <SongSearchResultsContainer songs={searchResults.songs} searchInput={searchInput} />
        {/* LYRICS: songs with a matching line (PLAN/19 D6) */}
        {(activeFilter === 'All' || activeFilter === 'Songs') && (
          <LyricsSearchResultsContainer searchInput={searchInput} />
        )}
        {/* ARTIST SEARCH RESULTS */}
        <ArtistsSearchResultsContainer
          artists={searchResults.artists}
          searchInput={searchInput}
          noOfVisibleArtists={noOfArtists}
        />
        {/* ALBUM SEARCH RESULTS */}
        <AlbumSearchResultsContainer
          albums={searchResults.albums}
          searchInput={searchInput}
          noOfVisibleAlbums={noOfAlbums}
        />
        {/* PLAYLIST SEARCH RESULTS */}
        <PlaylistSearchResultsContainer
          playlists={searchResults.playlists}
          searchInput={searchInput}
          noOfVisiblePlaylists={noOfPlaylists}
        />
        {/* GENRE SEARCH RESULTS */}
        <GenreSearchResultsContainer
          genres={searchResults.genres}
          searchInput={searchInput}
          noOfVisibleGenres={noOfGenres}
        />
        {/* NO SEARCH RESULTS PLACEHOLDER */}
        {searchStatus === 'ready' && (
          <NoSearchResultsContainer
            searchInput={searchInput}
            searchResults={searchResults}
            updateSearchInput={updateSearchInput}
          />
        )}
        {/* SEARCH START PLACEHOLDER */}
        <SearchStartPlaceholder
          searchResults={searchResults}
          searchInput={searchInput}
          updateSearchInput={updateSearchInput}
        />
      </div>
    </MainContainer>
  );
};

export default SearchPage;
