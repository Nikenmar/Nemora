import { useEffect, useMemo, useRef, useState } from 'react';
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

interface PlaylistSongsCache {
  ids: string[] | undefined;
  order: SongSortTypes;
  filter: SongFilterTypes;
  /** Highest limit fulfilled (`Infinity` means all items). */
  loadedLimit: number;
  /** True when the backend already returned all resolvable songs for `(ids, order, filter)`. */
  exhausted: boolean;
  songs: SongData[];
}

/**
 * Sort the whole playlist before taking the preview. Smart lists already have a ranked order.
 * Delegates order-preserving early limit to Rust H1.2 so missing IDs never shorten previews,
 * and reuses loaded rows on width shrink without redundant IPC.
 */
export const usePlaylistSongs = (
  ids: string[] | undefined,
  order: SongSortTypes,
  filter: SongFilterTypes = 'notSelected',
  limit?: number
) => {
  const [loadedSongs, setLoadedSongs] = useState<SongData[]>([]);
  const cacheRef = useRef<PlaylistSongsCache | null>(null);

  useEffect(() => {
    if (!ids?.length) {
      cacheRef.current = null;
      setLoadedSongs([]);
      return;
    }

    const neededLimit = limit && limit > 0 ? limit : Infinity;
    const cached = cacheRef.current;
    const sameInputs =
      cached !== null &&
      cached.ids === ids &&
      cached.order === order &&
      cached.filter === filter;

    if (sameInputs && (neededLimit <= cached.loadedLimit || cached.exhausted)) {
      return;
    }

    let stale = false;
    const preserveOrder = order === 'addedOrder';
    window.api.audioLibraryControls
      .getSongInfo(ids, order, filter, limit, preserveOrder)
      .then((rows) => {
        if (stale || !Array.isArray(rows)) return;
        const exhausted =
          neededLimit === Infinity || rows.length < neededLimit || rows.length >= ids.length;
        cacheRef.current = {
          ids,
          order,
          filter,
          loadedLimit: neededLimit,
          exhausted,
          songs: rows
        };
        setLoadedSongs(rows);
      })
      .catch((error) => {
        // Distinguish request failure from an authentic empty result.
        console.error(error);
      });
    return () => {
      stale = true;
    };
  }, [ids, order, filter, limit]);

  return useMemo(
    () => (limit && limit > 0 && loadedSongs.length > limit ? loadedSongs.slice(0, limit) : loadedSongs),
    [loadedSongs, limit]
  );
};
