import { isSelectAll } from '@renderer/utils/shortcutKey';
import { lazy, useCallback, useContext, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import useSelectAllHandler from '../../hooks/useSelectAllHandler';
import storage from '../../utils/localStorage';
import i18n from '../../i18n';

import { Playlist } from './Playlist';
import Button from '../Button';
import MainContainer from '../MainContainer';
import Dropdown, { type DropdownOption } from '../Dropdown';
import VirtualizedGrid from '../VirtualizedGrid';
import { useStore } from '@tanstack/react-store';
import { store } from '@renderer/store';
import {
  createCoalescedLoader,
  parseDataUpdateBatch,
  shouldRefreshPlaylistsPage
} from '../../other/dataUpdateBatches';

const NewPlaylistPrompt = lazy(() => import('./NewPlaylistPrompt'));
const SpotifyImportPrompt = lazy(() => import('./SpotifyImportPrompt'));

const playlistSortOptions: DropdownOption<PlaylistSortTypes>[] = [
  { label: i18n.t('sortTypes.aToZ'), value: 'aToZ' },
  { label: i18n.t('sortTypes.zToA'), value: 'zToA' },
  {
    label: i18n.t('sortTypes.noOfSongsDescending'),
    value: 'noOfSongsDescending'
  },
  {
    label: i18n.t('sortTypes.noOfSongsAscending'),
    value: 'noOfSongsAscending'
  }
];

const MIN_ITEM_WIDTH = 175;
const MIN_ITEM_HEIGHT = 220;

const PlaylistsPage = () => {
  const currentlyActivePage = useStore(store, (state) => state.currentlyActivePage);
  const multipleSelectionsData = useStore(store, (state) => state.multipleSelectionsData);
  const sortingStates = useStore(store, (state) => state.localStorage.sortingStates);
  const isMultipleSelectionEnabled = useStore(
    store,
    (state) => state.multipleSelectionsData.isEnabled
  );

  const {
    changePromptMenuData,
    updateContextMenuData,
    updateCurrentlyActivePageData,
    toggleMultipleSelections
  } = useContext(AppUpdateContext);
  const { t } = useTranslation();

  const [playlists, setPlaylists] = useState([] as Playlist[]);
  const [sortingOrder, setSortingOrder] = useState<PlaylistSortTypes>(
    (currentlyActivePage?.data?.sortingOrder as PlaylistSortTypes) ||
      sortingStates?.playlistsPage ||
      'aToZ'
  );

  useEffect(() => {
    const loader = createCoalescedLoader(async (isCurrent) => {
      const res = await window.api.playlistsData.getPlaylistData([], sortingOrder);
      if (isCurrent() && Array.isArray(res)) {
        setPlaylists(res);
      }
    });
    loader.restart();

    const managePlaylistDataUpdatesInPlaylistsPage = (e: Event) => {
      if ('detail' in e) {
        const dataEvents = (e as DetailAvailableEvent<DataUpdateEvent[]>).detail;
        const batch = parseDataUpdateBatch(dataEvents);
        if (shouldRefreshPlaylistsPage(batch)) {
          loader.trigger();
        }
      }
    };
    document.addEventListener('app/dataUpdates', managePlaylistDataUpdatesInPlaylistsPage);
    return () => {
      loader.dispose();
      document.removeEventListener('app/dataUpdates', managePlaylistDataUpdatesInPlaylistsPage);
    };
  }, [sortingOrder]);

  useEffect(() => {
    storage.sortingStates.setSortingStates('playlistsPage', sortingOrder);
  }, [sortingOrder]);

  const selectAllHandler = useSelectAllHandler(playlists, 'playlist', 'playlistId');

  const createNewPlaylist = useCallback(
    () =>
      changePromptMenuData(
        true,
        <NewPlaylistPrompt
          currentPlaylists={playlists}
          updatePlaylists={(newPlaylists) => setPlaylists(newPlaylists)}
        />
      ),
    [changePromptMenuData, playlists]
  );

  const importFromSpotify = useCallback(
    () => changePromptMenuData(true, <SpotifyImportPrompt />, '!w-[44rem] !max-w-[90vw]'),
    [changePromptMenuData]
  );

  return (
    <MainContainer
      className="main-container appear-from-bottom playlists-list-container mb-0 !h-full !pb-0"
      onContextMenu={(e) =>
        updateContextMenuData(
          true,
          [
            {
              label: t('playlistsPage.createNewPlaylist'),
              handlerFunction: createNewPlaylist,
              iconName: 'add'
            },
            {
              label: t('playlistsPage.importPlaylist'),
              iconName: 'publish',
              handlerFunction: () =>
                window.api.playlistsData.importPlaylist().catch((err) => console.error(err))
            },
            {
              label: t('spotifyImport.title'),
              iconName: 'link',
              handlerFunction: importFromSpotify
            }
          ],
          e.pageX,
          e.pageY
        )
      }
      focusable
      onKeyDown={(e) => {
        if (isSelectAll(e)) {
          e.stopPropagation();
          selectAllHandler();
        }
      }}
    >
      <>
        <div className="title-container mb-5 mt-1 flex flex-col gap-3 pr-4 text-ink">
          <div className="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1">
            <h1 className="text-page font-semibold text-ink">{t('common.playlist_other')}</h1>
            <div className="other-stats-container flex items-center text-small text-ink-dim">
              {isMultipleSelectionEnabled &&
              multipleSelectionsData.multipleSelections.length > 0 ? (
                <div className="text-small font-medium text-echo">
                  {t('common.selectionWithCount', {
                    count: multipleSelectionsData.multipleSelections.length
                  })}
                </div>
              ) : (
                playlists.length > 0 && (
                  <span className="no-of-artists">
                    {t('common.playlistWithCount', { count: playlists.length })}
                  </span>
                )
              )}
            </div>
          </div>
          {playlists.length > 0 && (
            <div className="other-control-container flex flex-wrap items-center gap-2">
              <Button
                label={t(`playlistsPage.addPlaylist`)}
                className="add-new-playlist-btn !mr-0"
                iconName="add"
                variant="primary"
                clickHandler={createNewPlaylist}
              />
              <Button
                className="select-btn !mr-0"
                iconName={isMultipleSelectionEnabled ? 'remove_done' : 'checklist'}
                isActive={isMultipleSelectionEnabled}
                clickHandler={() =>
                  toggleMultipleSelections(!isMultipleSelectionEnabled, 'playlist')
                }
                tooltipLabel={t(`common.${isMultipleSelectionEnabled ? 'unselectAll' : 'select'}`)}
              />
              <Button
                label={t(`playlistsPage.importPlaylist`)}
                className="import-playlist-btn !mr-0"
                iconName="publish"
                clickHandler={(_, setIsDisabled, setIsPending) => {
                  setIsDisabled(true);
                  setIsPending(true);

                  return window.api.playlistsData
                    .importPlaylist()
                    .finally(() => {
                      setIsDisabled(false);
                      setIsPending(false);
                    })
                    .catch((err) => console.error(err));
                }}
              />
              <Button
                label={t('spotifyImport.button')}
                className="spotify-import-btn !mr-0"
                iconName="link"
                clickHandler={importFromSpotify}
              />
              <Dropdown
                name="playlistsSortDropdown"
                value={sortingOrder}
                options={playlistSortOptions}
                onChange={(e) => {
                  const playlistSortType = e.currentTarget.value as PlaylistSortTypes;
                  updateCurrentlyActivePageData((currentData) => ({
                    ...currentData,
                    sortingOrder: playlistSortType
                  }));
                  setSortingOrder(playlistSortType);
                }}
              />
            </div>
          )}
        </div>

        <div className="playlists-container appear-from-bottom flex h-full flex-wrap delay-100">
          {playlists && playlists.length > 0 && (
            <VirtualizedGrid
              data={playlists}
              fixedItemWidth={MIN_ITEM_WIDTH}
              fixedItemHeight={MIN_ITEM_HEIGHT}
              // scrollTopOffset={currentlyActivePage.data?.scrollTopOffset}
              itemContent={(index, playlist) => {
                return <Playlist index={index} selectAllHandler={selectAllHandler} {...playlist} />;
              }}
            />
          )}
        </div>
      </>
    </MainContainer>
  );
};

export default PlaylistsPage;
