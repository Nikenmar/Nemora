import { isSelectAll } from '@renderer/utils/shortcutKey';
import { useCallback, useContext, useEffect, useReducer, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import useSelectAllHandler from '../../hooks/useSelectAllHandler';
import storage from '../../utils/localStorage';

import Song from './Song';
import LibraryWelcome from '../ui/LibraryWelcome';
import MainContainer from '../MainContainer';
import TitleContainer from '../TitleContainer';
import EmptyState from '../ui/EmptyState';
import { SkeletonRows } from '../ui/Skeleton';
import VirtualizedList from '../VirtualizedList';

import { songSortOptions, songFilterOptions } from './SongOptions';

import { useStore } from '@tanstack/react-store';
import { store } from '@renderer/store';
import { SONG_ROW_HEIGHT } from './songRowHeight';
import {
  createCoalescedLoader,
  parseDataUpdateBatch,
  shouldRefreshSongsPage,
  type CoalescedLoader
} from '../../other/dataUpdateBatches';

interface SongPageReducer {
  loading: boolean;
  songsData: AudioInfo[];
  sortingOrder: SongSortTypes;
  filteringOrder: SongFilterTypes;
}

type SongPageReducerActionTypes = 'SONGS_DATA' | 'SORTING_ORDER' | 'FILTERING_ORDER';

const reducer = (
  state: SongPageReducer,
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  action: { type: SongPageReducerActionTypes; data: any }
): SongPageReducer => {
  switch (action.type) {
    case 'SONGS_DATA':
      return {
        ...state,
        loading: false,
        songsData: action.data
      };
    case 'SORTING_ORDER':
      return {
        ...state,
        sortingOrder: action.data
      };
    case 'FILTERING_ORDER':
      return {
        ...state,
        filteringOrder: action.data
      };
    default:
      return state;
  }
};

const SongsPage = () => {
  const currentlyActivePage = useStore(store, (state) => state.currentlyActivePage);
  const localStorageData = useStore(store, (state) => state.localStorage);
  const isMultipleSelectionEnabled = useStore(
    store,
    (state) => state.multipleSelectionsData.isEnabled
  );
  const multipleSelectionsData = useStore(store, (state) => state.multipleSelectionsData);

  const { createQueue, playSong, updateCurrentlyActivePageData, toggleMultipleSelections } =
    useContext(AppUpdateContext);
  const { t } = useTranslation();

  const [content, dispatch] = useReducer(reducer, {
    loading: true,
    songsData: [],
    sortingOrder:
      (currentlyActivePage?.data?.sortingOrder as SongSortTypes) ||
      localStorageData?.sortingStates?.songsPage ||
      'aToZ',
    filteringOrder: 'notSelected'
  });

  const loaderRef = useRef<CoalescedLoader | null>(null);
  const triggerSongsFetch = useCallback(() => {
    loaderRef.current?.restart();
  }, []);

  useEffect(() => {
    const loader = createCoalescedLoader(async (isCurrent) => {
      const res = await window.api.audioLibraryControls.getAllSongs(
        content.sortingOrder,
        content.filteringOrder
      );
      if (isCurrent() && res && Array.isArray(res.data)) {
        dispatch({ type: 'SONGS_DATA', data: res.data });
      }
    });
    loaderRef.current = loader;
    loader.restart();

    const manageSongsDataUpdatesInSongsPage = (e: Event) => {
      if ('detail' in e) {
        const dataEvents = (e as DetailAvailableEvent<DataUpdateEvent[]>).detail;
        const batch = parseDataUpdateBatch(dataEvents);
        if (shouldRefreshSongsPage(batch, content.sortingOrder)) {
          loader.trigger();
        }
      }
    };
    document.addEventListener('app/dataUpdates', manageSongsDataUpdatesInSongsPage);
    return () => {
      loader.dispose();
      if (loaderRef.current === loader) loaderRef.current = null;
      document.removeEventListener('app/dataUpdates', manageSongsDataUpdatesInSongsPage);
    };
  }, [content.filteringOrder, content.sortingOrder]);

  useEffect(() => {
    storage.sortingStates.setSortingStates('songsPage', content.sortingOrder);
  }, [content.sortingOrder]);

  const selectAllHandler = useSelectAllHandler(content.songsData, 'songs', 'songId');

  const handleSongPlayBtnClick = useCallback(
    (currSongId: string) => {
      const queueSongIds = content.songsData
        .filter((song) => !song.isBlacklisted)
        .map((song) => song.songId);
      createQueue(queueSongIds, 'songs', false, undefined, false);
      playSong(currSongId, true);
    },
    [content.songsData, createQueue, playSong]
  );

  const hasSongs = content.songsData.length > 0;
  const filtered = content.filteringOrder !== 'notSelected';
  if (!hasSongs && !filtered) {
    return (
      <MainContainer className="songs-list-container !h-full overflow-y-auto [scrollbar-gutter:stable]">
        {content.loading ? <SkeletonRows count={10} /> : <LibraryWelcome onImported={triggerSongsFetch} />}
      </MainContainer>
    );
  }

  return (
    <MainContainer
      className="main-container appear-from-bottom songs-list-container !h-full overflow-hidden !pb-0"
      focusable
      onKeyDown={(e) => {
        if (hasSongs && isSelectAll(e)) {
          e.stopPropagation();
          selectAllHandler();
        }
      }}
    >
      <TitleContainer
        title={t('common.song_other')}
        otherItems={[
          isMultipleSelectionEnabled && multipleSelectionsData.multipleSelections.length > 0 ? (
            <span key="meta" className="text-small font-medium text-echo">
              {t('common.selectionWithCount', {
                count: multipleSelectionsData.multipleSelections.length
              })}
            </span>
          ) : (
            <span key="meta" className="no-of-songs text-small text-ink-dim">
              {t('common.songWithCount', { count: content.songsData.length })}
            </span>
          )
        ]}
        buttons={[
          {
            label: t('common.playAll'),
            iconName: 'play_arrow',
            variant: 'primary',
            className: 'play-all-btn',
            isDisabled: !hasSongs,
            clickHandler: () =>
              createQueue(
                content.songsData.filter((song) => !song.isBlacklisted).map((song) => song.songId),
                'songs',
                false,
                undefined,
                true
              )
          },
          {
            label: t('common.shuffleAndPlay'),
            iconName: 'shuffle',
            className: 'shuffle-and-play-all-btn',
            isDisabled: !hasSongs,
            clickHandler: () =>
              createQueue(
                content.songsData.filter((song) => !song.isBlacklisted).map((song) => song.songId),
                'songs',
                true,
                undefined,
                true
              )
          },
          {
            iconName: isMultipleSelectionEnabled ? 'remove_done' : 'checklist',
            className: 'select-btn',
            isDisabled: !hasSongs,
            isActive: isMultipleSelectionEnabled && multipleSelectionsData.selectionType === 'songs',
            tooltipLabel: t(
              `common.${
                isMultipleSelectionEnabled && multipleSelectionsData.selectionType === 'songs'
                  ? 'unselectAll'
                  : 'select'
              }`
            ),
            clickHandler: () => toggleMultipleSelections(!isMultipleSelectionEnabled, 'songs')
          },
          {
            label: t('settingsPage.resyncLibrary'),
            iconName: 'sync',
            inOverflowMenu: true,
            clickHandler: () => window.api.audioLibraryControls.resyncSongsLibrary()
          }
        ]}
        dropdowns={[
          {
            name: 'songsPageFilterDropdown',
            type: `${t('common.filterBy')} :`,
            value: content.filteringOrder,
            options: songFilterOptions,
            onChange: (e) => {
              updateCurrentlyActivePageData((currentPageData) => ({
                ...currentPageData,
                filteringOrder: e.currentTarget.value as SongFilterTypes
              }));
              dispatch({ type: 'FILTERING_ORDER', data: e.currentTarget.value });
            }
          },
          {
            name: 'songsPageSortDropdown',
            type: `${t('common.sortBy')} :`,
            value: content.sortingOrder,
            options: songSortOptions,
            onChange: (e) => {
              updateCurrentlyActivePageData((currentPageData) => ({
                ...currentPageData,
                sortingOrder: e.currentTarget.value as SongSortTypes
              }));
              dispatch({ type: 'SORTING_ORDER', data: e.currentTarget.value });
            }
          }
        ]}
      />
      {hasSongs ? (
        <div className="songs-container appear-from-bottom min-h-0 flex-1 delay-100">
          <VirtualizedList
            data={content.songsData}
            fixedItemHeight={SONG_ROW_HEIGHT}
            scrollTopOffset={currentlyActivePage.data?.scrollTopOffset}
            itemContent={(index, song) => {
              if (song)
                return (
                  <Song
                    key={index}
                    index={index}
                    isIndexingSongs={localStorageData?.preferences.isSongIndexingEnabled}
                    onPlayClick={handleSongPlayBtnClick}
                    selectAllHandler={selectAllHandler}
                    {...song}
                  />
                );
              return <div>Bad Index</div>;
            }}
          />
        </div>
      ) : (
        <EmptyState className="flex-1" iconName="filter_list" title={t('searchPage.noResults')} />
      )}
    </MainContainer>
  );
};

export default SongsPage;
