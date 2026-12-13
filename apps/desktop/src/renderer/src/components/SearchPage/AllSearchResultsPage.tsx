import { useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { Trans, useTranslation } from 'react-i18next';
import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import log from '../../utils/log';

import Button from '../Button';
import MainContainer from '../MainContainer';

import AllSongResults from './All_Search_Result_Containers/AllSongResults';
import AllArtistResults from './All_Search_Result_Containers/AllArtistResults';
import AllPlaylistResults from './All_Search_Result_Containers/AllPlaylistResults';
import AllAlbumResults from './All_Search_Result_Containers/AllAlbumResults';
import AllGenreResults from './All_Search_Result_Containers/AllGenreResults';
import { useStore } from '@tanstack/react-store';
import { store } from '@renderer/store';

type AllSearchResultProp = {
  searchQuery: string;
  searchFilter: SearchFilters;
};

const AllSearchResultsPage = () => {
  const currentlyActivePage = useStore(store, (state) => state.currentlyActivePage);
  const isMultipleSelectionEnabled = useStore(
    store,
    (state) => state.multipleSelectionsData.isEnabled
  );

  const { toggleMultipleSelections } = useContext(AppUpdateContext);
  const data = currentlyActivePage.data as AllSearchResultProp;
  const { t } = useTranslation();

  const [searchResults, setSearchResults] = useState({
    albums: [],
    artists: [],
    songs: [],
    playlists: [],
    genres: [],
    availableResults: []
  } as SearchResult);

  const selectedType = useMemo((): QueueTypes | undefined => {
    if (data.searchFilter === 'Songs') return 'songs';
    if (data.searchFilter === 'Artists') return 'artist';
    if (data.searchFilter === 'Playlists') return 'playlist';
    if (data.searchFilter === 'Albums') return 'album';
    if (data.searchFilter === 'Genres') return 'genre';
    return undefined;
  }, [data.searchFilter]);

  const latestRequestRef = useRef(0);
  const searchQuery = data.searchQuery;
  const searchFilter = data.searchFilter;

  const fetchSearchResults = useCallback(() => {
    const requestId = ++latestRequestRef.current;
    if (searchQuery.trim() !== '') {
      window.api.search
        .search(searchFilter, searchQuery, false)
        .then((results) => {
          if (latestRequestRef.current !== requestId) return;
          setSearchResults(results);
        })
        .catch((err) => {
          if (latestRequestRef.current !== requestId) return;
          log(err, undefined, 'WARN');
        });
    } else
      setSearchResults({
        albums: [],
        artists: [],
        songs: [],
        playlists: [],
        genres: [],
        availableResults: []
      });
  }, [searchFilter, searchQuery]);

  useEffect(() => {
    fetchSearchResults();
    const manageSearchResultsUpdatesInAllSearchResultsPage = (e: Event) => {
      if ('detail' in e) {
        const dataEvents = (e as DetailAvailableEvent<DataUpdateEvent[]>).detail;
        if (
          dataEvents.some(
            (event) =>
              event.dataType === 'songs' ||
              event.dataType === 'artists' ||
              event.dataType === 'albums' ||
              event.dataType === 'playlists/newPlaylist' ||
              event.dataType === 'playlists/deletedPlaylist' ||
              event.dataType === 'genres/newGenre' ||
              event.dataType === 'genres/deletedGenre' ||
              event.dataType === 'blacklist/songBlacklist'
          )
        )
          fetchSearchResults();
      }
    };
    document.addEventListener('app/dataUpdates', manageSearchResultsUpdatesInAllSearchResultsPage);
    return () => {
      latestRequestRef.current += 1;
      document.removeEventListener(
        'app/dataUpdates',
        manageSearchResultsUpdatesInAllSearchResultsPage
      );
    };
  }, [fetchSearchResults]);

  return (
    <MainContainer className="main-container all-search-results-container !h-full !pb-0">
      <>
        <div className="title-container mb-8 mt-1 flex items-center pr-4 text-page font-semibold text-ink">
          <div className="container flex">
            <Trans
              i18nKey={`searchPage.${
                data.searchFilter === 'All' ? 'showingResultsFor' : 'showingResultsForWithFilter'
              }`}
              values={{
                query: data.searchQuery,
                filter: t(
                  `common.${
                    selectedType === undefined || selectedType === 'songs' ? 'song' : selectedType
                  }_other`
                )
              }}
              components={{
                span: (
                  <span className="search-query mx-2 text-echo" />
                )
              }}
            />
          </div>
          <div className="other-controls-container flex">
            <Button
              label={t(`common.${isMultipleSelectionEnabled ? 'unselectAll' : 'select'}`)}
              className="select-btn text-sm md:text-lg md:[&>.button-label-text]:hidden md:[&>.icon]:mr-0"
              iconName={isMultipleSelectionEnabled ? 'remove_done' : 'checklist'}
              clickHandler={() => {
                toggleMultipleSelections(!isMultipleSelectionEnabled, selectedType);
              }}
              isDisabled={selectedType === undefined}
              tooltipLabel={t(`common.${isMultipleSelectionEnabled ? 'unselectAll' : 'select'}`)}
            />
          </div>
        </div>

        {data.searchFilter === 'Songs' && <AllSongResults songData={searchResults.songs} />}
        {data.searchFilter === 'Artists' && <AllArtistResults artistData={searchResults.artists} />}
        {data.searchFilter === 'Playlists' && (
          <AllPlaylistResults playlistData={searchResults.playlists} />
        )}
        {data.searchFilter === 'Albums' && <AllAlbumResults albumData={searchResults.albums} />}
        {data.searchFilter === 'Genres' && <AllGenreResults genreData={searchResults.genres} />}
      </>
    </MainContainer>
  );
};

export default AllSearchResultsPage;
