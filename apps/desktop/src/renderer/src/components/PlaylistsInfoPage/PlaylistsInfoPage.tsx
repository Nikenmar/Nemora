import { isSelectAll } from '@renderer/utils/shortcutKey';
import { lazy, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import { useDefaultPlaylistOrder, usePlaylist, usePlaylistSongs } from '../../hooks/usePlaylist';
import useSelectAllHandler from '../../hooks/useSelectAllHandler';

import Song from '../SongsPage/Song';
import MainContainer from '../MainContainer';

import PlaylistInfoAndImgContainer from './PlaylistInfoAndImgContainer';
import TitleContainer from '../TitleContainer';
import { songSortOptions, songFilterOptions } from '../SongsPage/SongOptions';
import VirtualizedList from '../VirtualizedList';
import { useStore } from '@tanstack/react-store';
import { store, selectPreferences } from '@renderer/store';
import { SONG_ROW_HEIGHT } from '../SongsPage/songRowHeight';

const SensitiveActionConfirmPrompt = lazy(() => import('../SensitiveActionConfirmPrompt'));
const RefreshRediscoverPrompt = lazy(() => import('./RefreshRediscoverPrompt'));

/**
 * Rediscover regenerates itself the first time it is OPENED in a session, not
 * at startup.
 *
 * Electron rebuilt it during boot (src/main/main.ts:194), which the port never
 * carried over, so the playlist went stale across launches. Doing it at startup
 * again would make every launch pay for a list most sessions never look at;
 * doing it on open costs nothing until the user is actually standing in front
 * of it, and gives them the same thing: a list that is fresh when they see it.
 *
 * Module scope on purpose - it is per app run, not per mount, so walking away
 * from the page and coming back does not regenerate the list under the user.
 * A reload or a restart is a new session and refreshes again.
 */
let rediscoverRefreshedThisSession = false;

const PlaylistInfoPage = () => {
  const currentlyActivePage = useStore(store, (state) => state.currentlyActivePage);
  const queue = useStore(store, (state) => state.localStorage.queue);
  const playlistSortingState = useDefaultPlaylistOrder();
  const preferences = useStore(store, selectPreferences('isSongIndexingEnabled'));
  const {
    updateQueueData,
    changePromptMenuData,
    addNewNotifications,
    createQueue,
    updateCurrentlyActivePageData,
    playSong
  } = useContext(AppUpdateContext);
  const { t } = useTranslation();

  const playlistId = currentlyActivePage.data?.playlistId as string | undefined;
  const playlistData = usePlaylist(playlistId);
  const [sortingOrder, setSortingOrder] = useState<SongSortTypes>(
    (currentlyActivePage?.data?.sortingOrder as SongSortTypes) || playlistSortingState
  );
  const [filteringOrder, setFilteringOrder] = useState<SongFilterTypes>('notSelected');

  const playlistSongs = usePlaylistSongs(playlistData?.songs, sortingOrder, filteringOrder);

  useEffect(() => {
    if (playlistId !== 'Rediscover') return;
    if (rediscoverRefreshedThisSession) return;
    rediscoverRefreshedThisSession = true;

    // usePlaylist reads the new IDs when the runtime announces playlists/rediscover.
    window.api.playlistsData
      .refreshRediscoverPlaylist()
      .catch((err) => console.error('Rediscover could not be refreshed on open.', err));
  }, [playlistId]);

  const selectAllHandler = useSelectAllHandler(playlistSongs, 'songs', 'songId');

  const handleSongPlayBtnClick = useCallback(
    (currSongId: string) => {
      const queueSongIds = playlistSongs
        .filter((song) => !song.isBlacklisted)
        .map((song) => song.songId);
      createQueue(queueSongIds, 'playlist', false, playlistId, false);
      playSong(currSongId, true);
    },
    [createQueue, playSong, playlistId, playlistSongs]
  );

  const listItems = useMemo(
    () => (playlistData ? [playlistData, ...playlistSongs] : []),
    [playlistData, playlistSongs]
  );

  const clearSongHistory = useCallback(() => {
    changePromptMenuData(
      true,
      <SensitiveActionConfirmPrompt
        title={t('settingsPage.confirmSongHistoryDeletion')}
        content={t('settingsPage.songHistoryDeletionDisclaimer')}
        confirmButton={{
          label: t('settingsPage.clearHistory'),
          clickHandler: () =>
            window.api.audioLibraryControls
              .clearSongHistory()
              .then(
                (res) =>
                  res.success &&
                  addNewNotifications([
                    {
                      id: 'queueCleared',
                      duration: 5000,
                      content: t('settingsPage.songHistoryDeletionSuccess')
                    }
                  ])
              )
              .catch((err) => console.error(err))
        }}
      />
    );
  }, [addNewNotifications, changePromptMenuData, t]);

  const refreshRediscover = useCallback(
    () => changePromptMenuData(true, <RefreshRediscoverPrompt />),
    [changePromptMenuData]
  );

  const addSongsToQueue = useCallback(() => {
    const validSongIds = playlistSongs
      .filter((song) => !song.isBlacklisted)
      .map((song) => song.songId);
    updateQueueData(undefined, [...queue.queue, ...validSongIds]);
    addNewNotifications([
      {
        id: `addedToQueue`,
        duration: 5000,
        content: t('notifications.addedToQueue', {
          count: validSongIds.length
        })
      }
    ]);
  }, [addNewNotifications, playlistSongs, queue.queue, t, updateQueueData]);

  const shuffleAndPlaySongs = useCallback(
    () =>
      createQueue(
        playlistSongs.filter((song) => !song.isBlacklisted).map((song) => song.songId),
        'playlist',
        true,
        playlistId,
        true
      ),
    [createQueue, playlistId, playlistSongs]
  );

  const playAllSongs = useCallback(
    () =>
      createQueue(
        playlistSongs.filter((song) => !song.isBlacklisted).map((song) => song.songId),
        'songs',
        false,
        playlistId,
        true
      ),
    [createQueue, playlistId, playlistSongs]
  );

  if (!playlistData) return null;

  return (
    <MainContainer
      className="main-container playlist-info-page-container !h-full px-8 !pb-0 !pr-0"
      focusable
      onKeyDown={(e) => {
        if (isSelectAll(e)) {
          e.stopPropagation();
          selectAllHandler();
        }
      }}
    >
      <TitleContainer
        title={playlistData.name}
        titleClassName="sr-only"
        className="pr-4"
        buttons={[
          {
            label: t('settingsPage.clearHistory'),
            iconName: 'clear',
            clickHandler: clearSongHistory,
            isVisible: playlistData.playlistId === 'History',
            isDisabled: !(playlistData.songs && playlistData.songs.length > 0)
          },
          {
            label: t('playlistsPage.refreshRediscover'),
            iconName: 'refresh',
            clickHandler: refreshRediscover,
            isVisible: playlistData.playlistId === 'Rediscover'
          },
          {
            label: t('common.playAll'),
            variant: 'primary',
            iconName: 'play_arrow',
            clickHandler: playAllSongs,
            isDisabled: !(playlistData.songs && playlistData.songs.length > 0)
          },
          {
            tooltipLabel: t('common.shuffleAndPlay'),
            iconName: 'shuffle',
            clickHandler: shuffleAndPlaySongs,
            isDisabled: !(playlistData.songs && playlistData.songs.length > 0)
          },
          {
            tooltipLabel: t('common.addToQueue'),
            iconName: 'add',
            clickHandler: addSongsToQueue,
            isDisabled: !(playlistData.songs && playlistData.songs.length > 0)
          }
        ]}
        dropdowns={[
          {
            name: 'songsPageFilterDropdown',
            type: `${t('common.filterBy')} :`,
            value: filteringOrder,
            options: songFilterOptions,
            onChange: (e) => {
              updateCurrentlyActivePageData((currentPageData) => ({
                ...currentPageData,
                filteringOrder: e.currentTarget.value as SongFilterTypes
              }));
              setFilteringOrder(e.currentTarget.value as SongFilterTypes);
            }
          },
          {
            name: 'PlaylistPageSortDropdown',
            type: `${t('common.sortBy')} :`,
            value: sortingOrder,
            options: songSortOptions.concat([
              { label: t('sortTypes.addedOrder'), value: 'addedOrder' }
            ]),
            onChange: (e) => {
              const order = e.currentTarget.value as SongSortTypes;
              updateCurrentlyActivePageData((currentPageData) => ({
                ...currentPageData,
                sortingOrder: order
              }));
              setSortingOrder(order);
            },
            isDisabled: !(playlistData.songs && playlistData.songs.length > 0)
          }
        ]}
      />
      <VirtualizedList
        data={listItems}
        fixedItemHeight={SONG_ROW_HEIGHT}
        scrollTopOffset={currentlyActivePage.data?.scrollTopOffset}
        itemContent={(index, item) => {
          if ('songId' in item)
            return (
              <Song
                key={index}
                // # Since the first element is the PlaylistInfoAndImgContainer, we need to subtract 1
                index={index - 1}
                isIndexingSongs={preferences.isSongIndexingEnabled}
                onPlayClick={handleSongPlayBtnClick}
                selectAllHandler={selectAllHandler}
                {...item}
                trackNo={undefined}
                additionalContextMenuItems={[
                  {
                    label: t('playlistsPage.removeFromThisPlaylist'),
                    iconName: 'playlist_remove',
                    handlerFunction: () =>
                      window.api.playlistsData
                        .removeSongFromPlaylist(playlistData.playlistId, item.songId)
                        .then(
                          (res) =>
                            res.success &&
                            addNewNotifications([
                              {
                                id: `${item.songId}Removed`,
                                duration: 5000,
                                content: t('playlistsPage.removeSongFromPlaylistSuccess', {
                                  title: item.title,
                                  playlistName: playlistData.name
                                })
                              }
                            ])
                        )
                        .catch((err) => console.error(err))
                  }
                ]}
              />
            );
          return <PlaylistInfoAndImgContainer playlist={item} songs={playlistSongs} />;
        }}
      />
      {playlistSongs.length === 0 && (
        <div className="no-songs-container appear-from-bottom relative flex h-full flex-grow flex-col items-center justify-center text-center text-lg font-light text-ink !opacity-80">
          <span className="ms-icon mb-4 text-5xl">brightness_empty</span>
          {t('playlist.empty')}
        </div>
      )}
    </MainContainer>
  );
};

PlaylistInfoPage.displayName = 'PlaylistInfoPage';
export default PlaylistInfoPage;
