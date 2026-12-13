import { useEffect, useState } from 'react';
import { useStore } from '@tanstack/react-store';
import { store } from '../store';
import {
  createCoalescedLoader,
  parseDataUpdateBatch,
  shouldRefreshPlaylist
} from '../other/dataUpdateBatches';

export const useDefaultPlaylistOrder = () =>
  useStore(store, (state) => state.localStorage.sortingStates?.songsPage || 'addedOrder');

/** The Home preview and the playlist page both follow the runtime's saved playlist. */
export const usePlaylist = (playlistId?: string) => {
  const [playlist, setPlaylist] = useState<Playlist>();

  useEffect(() => {
    if (!playlistId) {
      setPlaylist(undefined);
      return;
    }
    setPlaylist((prev) => (prev?.playlistId === playlistId ? prev : undefined));

    const loader = createCoalescedLoader(async (isCurrent) => {
      const res = await window.api.playlistsData.getPlaylistData([playlistId]);
      if (!isCurrent()) return;
      if (Array.isArray(res)) {
        // Explicit empty result (e.g. playlist deleted) resets state; errors never reach here.
        setPlaylist(res[0]);
      }
    });

    const onChange = (event: Event) => {
      const { detail } = event as CustomEvent<DataUpdateEvent[]>;
      const batch = parseDataUpdateBatch(detail);
      if (shouldRefreshPlaylist(batch, playlistId)) {
        loader.trigger();
      }
    };

    document.addEventListener('app/dataUpdates', onChange);
    loader.restart();
    return () => {
      loader.dispose();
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
        if (!stale && Array.isArray(rows)) setSongs(rows);
      })
      .catch((error) => {
        // Distinguish request failure from an authentic empty result.
        console.error(error);
      });
    return () => {
      stale = true;
    };
  }, [ids, order, filter, limit]);
  return songs;
};
