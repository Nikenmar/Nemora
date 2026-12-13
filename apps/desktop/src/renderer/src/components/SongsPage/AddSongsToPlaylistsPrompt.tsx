import { useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { AppUpdateContext } from '../../contexts/AppUpdateContext';

import Checkbox from '../Checkbox';
import Button from '../Button';
import Img from '../Img';

interface AddSongsToPlaylistProp {
  songIds: string[];
  title?: string;
}

interface SelectablePlaylistProp extends Playlist {
  isChecked: boolean;
  playlistCheckedStateUpdateFunc: (_state: boolean) => void;
}

const SelectablePlaylist = (props: SelectablePlaylistProp) => {
  const { t } = useTranslation();

  const { playlistId, artworkPaths, name, songs, playlistCheckedStateUpdateFunc, isChecked } =
    props;

  return (
    <div
      className={`playlist appear-from-bottom group ${playlistId} mb-6 mr-4 flex h-52 w-[9.5rem] flex-col justify-between rounded-xl p-4 text-ink ${
        isChecked
          ? 'bg-accent !text-on-accent '
          : 'hover:bg-surface-2'
      }`}
      onClick={() => playlistCheckedStateUpdateFunc(!isChecked)}
      onKeyDown={() => playlistCheckedStateUpdateFunc(!isChecked)}
      role="button"
      tabIndex={0}
    >
      <div className="playlist-cover-and-checkbox-container relative h-[70%] overflow-hidden">
        <Checkbox
          id={playlistId}
          checkedStateUpdateFunction={playlistCheckedStateUpdateFunc}
          isChecked={isChecked}
          className="absolute bottom-3 right-3"
        />
        <div className="playlist-cover-container h-full cursor-pointer overflow-hidden rounded-lg">
          <Img
            src={artworkPaths.artworkPath}
            alt="Playlist Cover"
            loading="lazy"
            className="h-full"
          />
        </div>
      </div>
      <div className="playlist-info-container">
        <div
          className="title playlist-title w-full overflow-hidden overflow-ellipsis whitespace-nowrap text-xl"
          title={name}
        >
          {name}
        </div>
        <div className="playlist-no-of-songs text-sm font-light">
          {t('common.songWithCount', { count: songs.length })}
        </div>
      </div>
    </div>
  );
};

interface SelectPlaylist extends Playlist {
  isSelected: boolean;
}

const AddSongsToPlaylistsPrompt = (props: AddSongsToPlaylistProp) => {
  const { changePromptMenuData, addNewNotifications } = useContext(AppUpdateContext);
  const { t } = useTranslation();

  const { songIds } = props;
  const [playlists, setPlaylists] = useState([] as SelectPlaylist[]);
  const [isSubmitting, setIsSubmitting] = useState(false);
  const submittingRef = useRef(false);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    let active = true;
    window.api.playlistsData
      .getPlaylistData([], undefined, true)
      .then((res) => {
        if (!active) return undefined;
        if (res.length > 0) {
          setPlaylists(() =>
            res
              .filter((playlist) => playlist.playlistId !== 'Rediscover')
              .map((playlist) => {
                return {
                  ...playlist,
                  isSelected:
                    songIds.length === 1 && playlist.songs.some((id) => songIds.includes(id))
                };
              })
          );
        }
        return undefined;
      })
      .catch((err) => console.error(err));
    return () => {
      active = false;
    };
  }, [songIds]);

  const addSongsToPlaylists = useCallback(() => {
    if (submittingRef.current) return;
    const selectedPlaylists = playlists.filter((playlist) => playlist.isSelected);
    if (selectedPlaylists.length === 0) {
      changePromptMenuData(false);
      return;
    }

    submittingRef.current = true;
    setIsSubmitting(true);

    const tasks = selectedPlaylists.map(async (playlist) => {
      if (playlist.playlistId === 'Favorites') {
        const result = await window.api.playerControls.toggleLikeSongs(songIds, true);
        if (!result) throw new Error('FAVORITES_UPDATE_FAILED');
        return { playlistId: playlist.playlistId };
      }
      const result = await window.api.playlistsData.addSongsToPlaylist(playlist.playlistId, songIds);
      if (!result || result.success === false) {
        throw new Error(result?.message || 'PLAYLIST_ADD_FAILED');
      }
      return { playlistId: playlist.playlistId };
    });

    void Promise.allSettled(tasks).then((settled) => {
      submittingRef.current = false;
      if (!mountedRef.current) return;
      setIsSubmitting(false);

      const failedIds = new Set<string>();
      let succeededCount = 0;

      settled.forEach((outcome, index) => {
        const playlist = selectedPlaylists[index];
        if (outcome.status === 'fulfilled') {
          succeededCount += 1;
        } else {
          console.error(outcome.reason);
          failedIds.add(playlist.playlistId);
        }
      });

      if (failedIds.size === 0) {
        addNewNotifications([
          {
            id: 'songAddedtoPlaylists',
            duration: 5000,
            iconName: 'playlist_add',
            content: t('addSongsToPlaylistsPrompt.songsAddedToPlaylists', {
              count: songIds.length,
              playlistCount: succeededCount
            })
          }
        ]);
        changePromptMenuData(false);
        return;
      }

      // Keep only failed playlists selected so the user can retry without duplicating successes.
      setPlaylists((prev) =>
        prev.map((playlist) => ({
          ...playlist,
          isSelected: failedIds.has(playlist.playlistId)
        }))
      );

      if (succeededCount > 0) {
        addNewNotifications([
          {
            id: 'songAddedtoPlaylistsPartial',
            duration: 7000,
            iconName: 'warning',
            iconClassName: 'ms-icon',
            content: t('addSongsToPlaylistsPrompt.partialAddFailure', {
              succeededCount,
              failedCount: failedIds.size
            })
          }
        ]);
      } else {
        addNewNotifications([
          {
            id: 'songAddedtoPlaylistsFailed',
            duration: 7000,
            iconName: 'error',
            iconClassName: 'ms-icon',
            content: t('addSongsToPlaylistsPrompt.addFailed', {
              count: failedIds.size
            })
          }
        ]);
      }
    });
  }, [playlists, songIds, addNewNotifications, t, changePromptMenuData]);

  const playlistComponents = useMemo(
    () =>
      playlists.length > 0
        ? playlists.map((playlist) => {
            return (
              <SelectablePlaylist
                name={playlist.name}
                createdDate={playlist.createdDate}
                playlistId={playlist.playlistId}
                songs={playlist.songs}
                artworkPaths={playlist.artworkPaths}
                isArtworkAvailable={playlist.isArtworkAvailable}
                isChecked={playlist.isSelected}
                playlistCheckedStateUpdateFunc={(state) => {
                  if (submittingRef.current) return;
                  setPlaylists((prevData) => {
                    return prevData.map((data) => {
                      if (data.playlistId === playlist.playlistId)
                        return { ...data, isSelected: state };
                      return data;
                    });
                  });
                }}
                key={playlist.playlistId}
              />
            );
          })
        : [],
    [playlists]
  );

  const noOfSelectedPlaylists = useMemo(
    () => playlists.filter((playlist) => playlist.isSelected).length,
    [playlists]
  );

  return (
    <>
      <div className="title-container mb-4 mt-1 flex items-center pr-4 text-title font-semibold text-ink">
        {t('addSongsToPlaylistsPrompt.selectPlaylistsToAdd', { count: songIds.length })}
      </div>
      {songIds.length > 1 && <p>&bull; {t('addSongsToPlaylistsPrompt.duplicationNotice')}</p>}
      {playlistComponents.length > 0 && (
        <div className="playlists-container mt-4 flex h-full flex-wrap">{playlistComponents}</div>
      )}
      <div className="buttons-and-other-info-container flex items-center justify-end">
        <span className="mr-12 text-echo">
          {t('common.selectionWithCount', { count: noOfSelectedPlaylists })}
        </span>
        <div className="buttons-container flex">
          <Button
            label={t('common.cancel')}
            iconName="close"
            isDisabled={isSubmitting}
            clickHandler={() => changePromptMenuData(false)}
          />
          <Button
            label={t('song.addToPlaylists')}
            iconName="playlist_add"
            isDisabled={isSubmitting}
            clickHandler={addSongsToPlaylists}
            className="!bg-accent px-6 text-on-accent "
          />
        </div>
      </div>
    </>
  );
};

export default AddSongsToPlaylistsPrompt;
