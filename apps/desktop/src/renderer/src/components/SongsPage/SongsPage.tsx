import { isSelectAll } from '@renderer/utils/shortcutKey';
import {
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore
} from 'react';
import { useTranslation } from 'react-i18next';
import { useStore } from '@tanstack/react-store';
import { store } from '@renderer/store';
import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import storage from '../../utils/localStorage';

import Button from '../Button';
import Song from './Song';
import LibraryWelcome from '../ui/LibraryWelcome';
import MainContainer from '../MainContainer';
import TitleContainer from '../TitleContainer';
import EmptyState from '../ui/EmptyState';
import { SkeletonRows } from '../ui/Skeleton';
import VirtualizedList from '../VirtualizedList';

import { songSortOptions, songFilterOptions } from './SongOptions';
import { computeNextSelection, playableSongIdsFromKeys } from './songSelection';
import { SongsPageLoader } from './songsPageLoader';

import { SONG_ROW_HEIGHT } from './songRowHeight';
import { parseDataUpdateBatch, shouldRefreshSongsPage } from '../../other/dataUpdateBatches';

const SongsPage = () => {
  const currentlyActivePage = useStore(store, (state) => state.currentlyActivePage);
  const localStorageData = useStore(store, (state) => state.localStorage);
  const isMultipleSelectionEnabled = useStore(
    store,
    (state) => state.multipleSelectionsData.isEnabled
  );
  const multipleSelectionsData = useStore(store, (state) => state.multipleSelectionsData);

  const {
    createQueue,
    playSong,
    playbackIntent,
    updateCurrentlyActivePageData,
    toggleMultipleSelections
  } = useContext(AppUpdateContext);
  const { t } = useTranslation();

  const [sortingOrder, setSortingOrder] = useState<SongSortTypes>(
    (currentlyActivePage?.data?.sortingOrder as SongSortTypes) ||
      localStorageData?.sortingStates?.songsPage ||
      'aToZ'
  );
  const [filteringOrder, setFilteringOrder] = useState<SongFilterTypes>(
    (currentlyActivePage?.data?.filteringOrder as SongFilterTypes) || 'notSelected'
  );

  const [loader] = useState(
    () =>
      new SongsPageLoader({
        getAllSongs: (sort, filter, pagination) =>
          window.api.audioLibraryControls.getAllSongs(sort, filter, pagination),
        getSongKeys: (sort, filter, pagination) =>
          window.api.audioLibraryControls.getSongKeys(sort, filter, pagination)
      })
  );
  const snapshot = useSyncExternalStore(loader.subscribe, loader.getSnapshot, loader.getSnapshot);

  const mountedRef = useRef(true);
  const initialScrollRef = useRef<number | null>(currentlyActivePage.data?.scrollTopOffset ?? 0);
  const selectionSeqRef = useRef(0);
  const playActionSeqRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      loader.dispose();
    };
  }, [loader]);

  useEffect(() => {
    const startOffset = initialScrollRef.current ?? 0;
    initialScrollRef.current = null;
    loader.reset(sortingOrder, filteringOrder, startOffset);

    const manageSongsDataUpdatesInSongsPage = (e: Event) => {
      if ('detail' in e) {
        const dataEvents = (e as DetailAvailableEvent<DataUpdateEvent[]>).detail;
        const batch = parseDataUpdateBatch(dataEvents);
        if (shouldRefreshSongsPage(batch, sortingOrder)) {
          loader.refreshForDataUpdate();
        }
      }
    };
    document.addEventListener('app/dataUpdates', manageSongsDataUpdatesInSongsPage);
    return () => {
      document.removeEventListener('app/dataUpdates', manageSongsDataUpdatesInSongsPage);
    };
  }, [filteringOrder, loader, sortingOrder]);

  useEffect(() => {
    storage.sortingStates.setSortingStates('songsPage', sortingOrder);
  }, [sortingOrder]);

  const selectAllHandler = useCallback(
    (upToId?: string) => {
      const actionGen = loader.getCurrentGeneration();
      const seq = ++selectionSeqRef.current;
      void loader
        .ensureKeys()
        .then((keys) => {
          if (
            !mountedRef.current ||
            loader.getCurrentGeneration() !== actionGen ||
            selectionSeqRef.current !== seq
          ) {
            return;
          }
          const current = store.state.multipleSelectionsData.multipleSelections;
          const next = computeNextSelection(current, keys.ids, upToId);
          toggleMultipleSelections(true, 'songs', next, true);
        })
        .catch((err) => {
          if (mountedRef.current && loader.getCurrentGeneration() === actionGen) {
            console.error(err);
          }
        });
    },
    [loader, toggleMultipleSelections]
  );

  const handleSongPlayBtnClick = useCallback(
    (currSongId: string) => {
      // Reserve S1 playback intent BEFORE awaiting compact keys so a later Next/click/stop/leave
      // cancels this operation before it can even touch the queue.
      const intentToken = playbackIntent?.begin();
      const actionGen = loader.getCurrentGeneration();
      const seq = ++playActionSeqRef.current;

      void loader
        .ensureKeys()
        .then((keys) => {
          if (
            !mountedRef.current ||
            loader.getCurrentGeneration() !== actionGen ||
            playActionSeqRef.current !== seq ||
            (playbackIntent && intentToken !== undefined && !playbackIntent.isCurrent(intentToken))
          ) {
            return;
          }
          const queueSongIds = playableSongIdsFromKeys(keys);
          if (!queueSongIds.includes(currSongId)) return;
          createQueue(queueSongIds, 'songs', false, undefined, false);
          playSong(currSongId, true);
        })
        .catch((err) => {
          if (mountedRef.current && loader.getCurrentGeneration() === actionGen) {
            console.error(err);
          }
        });
    },
    [createQueue, loader, playSong, playbackIntent]
  );

  const handleBulkPlay = useCallback(
    (shuffle: boolean) => {
      const intentToken = playbackIntent?.begin();
      const actionGen = loader.getCurrentGeneration();
      const seq = ++playActionSeqRef.current;

      void loader
        .ensureKeys()
        .then((keys) => {
          if (
            !mountedRef.current ||
            loader.getCurrentGeneration() !== actionGen ||
            playActionSeqRef.current !== seq ||
            (playbackIntent && intentToken !== undefined && !playbackIntent.isCurrent(intentToken))
          ) {
            return;
          }
          const queueSongIds = playableSongIdsFromKeys(keys);
          createQueue(queueSongIds, 'songs', shuffle, undefined, true);
        })
        .catch((err) => {
          if (mountedRef.current && loader.getCurrentGeneration() === actionGen) {
            console.error(err);
          }
        });
    },
    [createQueue, loader, playbackIntent]
  );

  const handleRangeChanged = useCallback(
    (range: { startIndex: number; endIndex: number }) => {
      loader.setVisibleRange(range.startIndex, range.endIndex);
    },
    [loader]
  );

  const hasSongs = snapshot.status === 'ready' && snapshot.total > 0;
  const filtered = filteringOrder !== 'notSelected';

  if (snapshot.status === 'initial' && !filtered) {
    return (
      <MainContainer className="songs-list-container !h-full overflow-y-auto [scrollbar-gutter:stable]">
        <SkeletonRows count={10} />
      </MainContainer>
    );
  }

  if (snapshot.status === 'ready' && snapshot.total === 0 && !filtered) {
    return (
      <MainContainer className="songs-list-container !h-full overflow-y-auto [scrollbar-gutter:stable]">
        <LibraryWelcome onImported={() => loader.refreshForDataUpdate()} />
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
              {t('common.songWithCount', { count: snapshot.total })}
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
            clickHandler: () => handleBulkPlay(false)
          },
          {
            label: t('common.shuffleAndPlay'),
            iconName: 'shuffle',
            className: 'shuffle-and-play-all-btn',
            isDisabled: !hasSongs,
            clickHandler: () => handleBulkPlay(true)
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
            value: filteringOrder,
            options: songFilterOptions,
            onChange: (e) => {
              const nextFilter = e.currentTarget.value as SongFilterTypes;
              updateCurrentlyActivePageData((currentPageData) => ({
                ...currentPageData,
                filteringOrder: nextFilter,
                scrollTopOffset: 0
              }));
              setFilteringOrder(nextFilter);
            }
          },
          {
            name: 'songsPageSortDropdown',
            type: `${t('common.sortBy')} :`,
            value: sortingOrder,
            options: songSortOptions,
            onChange: (e) => {
              const nextSort = e.currentTarget.value as SongSortTypes;
              updateCurrentlyActivePageData((currentPageData) => ({
                ...currentPageData,
                sortingOrder: nextSort,
                scrollTopOffset: 0
              }));
              setSortingOrder(nextSort);
            }
          }
        ]}
      />
      {snapshot.status === 'initial' ? (
        <div className="songs-container min-h-0 flex-1 overflow-y-auto">
          <SkeletonRows count={10} />
        </div>
      ) : snapshot.status === 'error' ? (
        <EmptyState
          className="flex-1"
          iconName="error_outline"
          title={t('songsPage.pageLoadFailed')}
          action={
            <Button
              label={t('common.retry')}
              iconName="refresh"
              clickHandler={() => loader.retryInitial()}
            />
          }
        />
      ) : hasSongs ? (
        <div className="songs-container appear-from-bottom min-h-0 flex-1 delay-100">
          <VirtualizedList
            totalCount={snapshot.total}
            fixedItemHeight={SONG_ROW_HEIGHT}
            scrollTopOffset={currentlyActivePage.data?.scrollTopOffset}
            onRangeChanged={handleRangeChanged}
            itemContent={(index) => {
              const song = loader.getRow(index);
              if (song) {
                return (
                  <Song
                    key={song.songId}
                    index={index}
                    isIndexingSongs={localStorageData?.preferences.isSongIndexingEnabled}
                    onPlayClick={handleSongPlayBtnClick}
                    selectAllHandler={selectAllHandler}
                    {...song}
                  />
                );
              }
              const pageIndex = loader.getPageIndex(index);
              if (snapshot.pageErrors.has(pageIndex)) {
                return (
                  <div
                    style={{ height: SONG_ROW_HEIGHT }}
                    className="song-row-error flex items-center justify-between gap-3 px-4 text-small text-ink-dim"
                    role="alert"
                  >
                    <span>{t('songsPage.pageLoadFailed')}</span>
                    <Button
                      label={t('common.retry')}
                      size="sm"
                      iconName="refresh"
                      clickHandler={() => loader.retryPage(pageIndex)}
                    />
                  </div>
                );
              }
              return (
                <div
                  style={{ height: SONG_ROW_HEIGHT }}
                  className="song-row-placeholder flex items-center gap-3 px-4"
                  aria-hidden="true"
                  tabIndex={-1}
                >
                  <div className="h-10 w-10 shrink-0 animate-pulse rounded-md bg-surface-2" />
                  <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                    <div className="h-3.5 w-48 max-w-[60%] animate-pulse rounded bg-surface-2" />
                    <div className="h-3 w-32 max-w-[40%] animate-pulse rounded bg-surface-2/70" />
                  </div>
                </div>
              );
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
