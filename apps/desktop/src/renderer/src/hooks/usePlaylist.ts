import { useEffect, useState } from 'react';
import { useStore } from '@tanstack/react-store';
import { store } from '../store';

export const useDefaultPlaylistOrder = () =>
  useStore(store, (state) => state.localStorage.sortingStates?.songsPage || 'addedOrder');

/** The Home preview and the playlist page both follow the runtime's saved playlist. */
export const usePlaylist = (playlistId?: string) => {
  const [playlist, setPlaylist] = useState<Playlist>();

  useEffect(() => {
    if (!playlistId) return;
    let request = 0;
    const load = () => {
      const current = ++request;
      window.api.playlistsData
        .getPlaylistData([playlistId])
        .then(([result]) => {
          if (current === request) setPlaylist(result);
        })
        .catch((err) => console.error(err));
    };
    const onChange = (event: Event) => {
      const { detail } = event as CustomEvent<DataUpdateEvent[]>;
      if (
        detail?.some(
          ({ dataType, eventData }) =>
            dataType === 'playlists' ||
            (playlistId === 'Rediscover' && dataType === 'playlists/rediscover') ||
            dataType === 'playlists/newSong' ||
            dataType === 'playlists/deletedSong' ||
            dataType === 'songs/deletedSong' ||
            dataType === 'songs/newSong' ||
            dataType === 'blacklist/songBlacklist' ||
            (dataType === 'songs/likes' && eventData.length > 1)
        )
      ) {
        load();
      }
    };

    document.addEventListener('app/dataUpdates', onChange);
    load();
    return () => {
      request++;
      document.removeEventListener('app/dataUpdates', onChange);
    };
  }, [playlistId]);

  return playlist?.playlistId === playlistId ? playlist : undefined;
};

/** Sort the whole playlist before taking the preview. Smart lists already have a ranked order. */
export const usePlaylistSongs = (
  ids: string[] | undefined,
  order: SongSortTypes,
  filter: SongFilterTypes = 'notSelected',
  limit?: number
) => {
  const [songs, setSongs] = useState<SongData[]>([]);
  useEffect(() => {
    if (!ids?.length) {
      setSongs([]);
      return;
    }
    let stale = false;
    const preserveOrder = order === 'addedOrder';
    const requested =
      preserveOrder && filter === 'notSelected' && limit ? ids.slice(0, limit) : ids;
    window.api.audioLibraryControls
      .getSongInfo(requested, order, filter, limit, preserveOrder)
      .then((rows) => {
        if (!stale) setSongs(rows ?? []);
      })
      .catch((error) => {
        if (!stale) setSongs([]);
        console.error(error);
      });
    return () => {
      stale = true;
    };
  }, [ids, order, filter, limit]);
  return songs;
};
