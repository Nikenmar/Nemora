const LISTENING_DEPENDENT_SORTS: ReadonlySet<SongSortTypes> = new Set([
  'allTimeMostListened',
  'allTimeLeastListened',
  'monthlyMostListened',
  'monthlyLeastListened'
]);

export interface DataUpdateBatchSummary {
  rawTypes: ReadonlySet<DataUpdateEventTypes>;
  songsStructural: boolean;
  songLikes: boolean;
  songListening: boolean;
  songLyrics: boolean;
  blacklist: boolean;
  artists: boolean;
  albums: boolean;
  genres: boolean;
  playlistsGeneral: boolean;
  playlistsCatalog: boolean;
  playlistItems: boolean;
  playlistHistory: boolean;
  playlistFavorites: boolean;
  playlistRediscover: boolean;
  musicFolders: boolean;
  queue: boolean;
  /**
   * Non-null only when every targeted playlist event in the batch carried explicit playlist IDs
   * in `eventData`. Rust notifications arrive with `eventData: []`, which resolves to `null`
   * ("unknown targets — refresh any affected playlist safely").
   */
  playlistTargetIds: ReadonlySet<string> | null;
}

const TARGETED_PLAYLIST_EVENTS: ReadonlySet<DataUpdateEventTypes> = new Set([
  'playlists/newSong',
  'playlists/deletedSong',
  'playlists/updatedPlaylist',
  'playlists/deletedPlaylist'
]);

const collectEventIds = (event: DataUpdateEvent): string[] => {
  if (!Array.isArray(event.eventData) || event.eventData.length === 0) return [];
  const ids: string[] = [];
  for (const item of event.eventData) {
    if (Array.isArray(item?.data)) {
      for (const id of item.data) {
        if (typeof id === 'string' && id.length > 0) ids.push(id);
      }
    }
  }
  return ids;
};

/**
 * Pure parser for a single `app/dataUpdates` event batch.
 * Rust emits every `dataType` with `eventData: []`, so consumers must never rely on
 * `eventData.length > 1` as the sole signal of a real update.
 */
export function parseDataUpdateBatch(
  events: readonly DataUpdateEvent[] | undefined | null
): DataUpdateBatchSummary {
  const rawTypes = new Set<DataUpdateEventTypes>();
  let songsStructural = false;
  let songLikes = false;
  let songListening = false;
  let songLyrics = false;
  let blacklist = false;
  let artists = false;
  let albums = false;
  let genres = false;
  let playlistsGeneral = false;
  let playlistsCatalog = false;
  let playlistItems = false;
  let playlistHistory = false;
  let playlistFavorites = false;
  let playlistRediscover = false;
  let musicFolders = false;
  let queue = false;

  let sawTargetedPlaylistEvent = false;
  let sawUntargetedPlaylistEvent = false;
  const targetedPlaylistIds = new Set<string>();

  if (Array.isArray(events)) {
    for (const event of events) {
      if (!event?.dataType) continue;
      const dt = event.dataType;
      rawTypes.add(dt);

      switch (dt) {
        case 'songs':
        case 'songs/newSong':
        case 'songs/updatedSong':
        case 'songs/deletedSong':
        case 'songs/artworks':
        case 'songs/palette':
          songsStructural = true;
          break;
        case 'songs/likes':
          songLikes = true;
          playlistFavorites = true;
          break;
        case 'songs/listeningData':
        case 'songs/listeningData/fullSongListens':
        case 'songs/listeningData/skips':
        case 'songs/listeningData/listens':
        case 'songs/listeningData/inNoOfPlaylists':
          songListening = true;
          break;
        case 'songs/lyrics':
          songLyrics = true;
          break;
        case 'blacklist':
        case 'blacklist/songBlacklist':
        case 'blacklist/folderBlacklist':
          blacklist = true;
          break;
        case 'artists':
        case 'artists/likes':
        case 'artists/newArtist':
        case 'artists/updatedArtist':
        case 'artists/deletedArtist':
        case 'artists/artworks':
          artists = true;
          break;
        case 'albums':
        case 'albums/newAlbum':
        case 'albums/updatedAlbum':
        case 'albums/deletedAlbum':
          albums = true;
          break;
        case 'genres':
        case 'genres/newGenre':
        case 'genres/updatedGenre':
        case 'genres/deletedGenre':
        case 'genres/backgroundColor':
          genres = true;
          break;
        case 'playlists':
          playlistsGeneral = true;
          playlistsCatalog = true;
          break;
        case 'playlists/newPlaylist':
        case 'playlists/updatedPlaylist':
        case 'playlists/deletedPlaylist':
          playlistsCatalog = true;
          break;
        case 'playlists/newSong':
        case 'playlists/deletedSong':
          playlistItems = true;
          break;
        case 'playlists/history':
        case 'userData/recentlyPlayedSongs':
          playlistHistory = true;
          break;
        case 'playlists/favorites':
          playlistFavorites = true;
          break;
        case 'playlists/rediscover':
          playlistRediscover = true;
          break;
        case 'userData/musicFolder':
          musicFolders = true;
          break;
        case 'userData/queue':
          queue = true;
          break;
        default:
          break;
      }

      if (TARGETED_PLAYLIST_EVENTS.has(dt)) {
        sawTargetedPlaylistEvent = true;
        const ids = collectEventIds(event);
        if (ids.length === 0) {
          sawUntargetedPlaylistEvent = true;
        } else {
          for (const id of ids) targetedPlaylistIds.add(id);
        }
      }
    }
  }

  return {
    rawTypes,
    songsStructural,
    songLikes,
    songListening,
    songLyrics,
    blacklist,
    artists,
    albums,
    genres,
    playlistsGeneral,
    playlistsCatalog,
    playlistItems,
    playlistHistory,
    playlistFavorites,
    playlistRediscover,
    musicFolders,
    queue,
    playlistTargetIds:
      sawTargetedPlaylistEvent && !sawUntargetedPlaylistEvent ? targetedPlaylistIds : null
  };
}

export const isListeningDependentSort = (sortOrder: SongSortTypes): boolean =>
  LISTENING_DEPENDENT_SORTS.has(sortOrder);

export function shouldRefreshSongsPage(
  batch: DataUpdateBatchSummary,
  sortingOrder: SongSortTypes
): boolean {
  return (
    batch.songsStructural ||
    batch.blacklist ||
    batch.songLikes ||
    (batch.songListening && isListeningDependentSort(sortingOrder))
  );
}

export function shouldRefreshPlaylist(
  batch: DataUpdateBatchSummary,
  playlistId: string
): boolean {
  if (playlistId === 'History') {
    return (
      batch.playlistHistory ||
      batch.playlistsGeneral ||
      batch.songsStructural ||
      batch.blacklist ||
      batch.songLikes
    );
  }
  if (playlistId === 'Favorites') {
    return (
      batch.playlistFavorites ||
      batch.playlistsGeneral ||
      batch.songsStructural ||
      batch.blacklist
    );
  }
  if (playlistId === 'Rediscover') {
    return (
      batch.playlistRediscover ||
      batch.playlistsGeneral ||
      batch.songsStructural ||
      batch.blacklist
    );
  }
  if (
    batch.playlistsGeneral ||
    batch.songsStructural ||
    batch.blacklist ||
    batch.songLikes
  ) {
    return true;
  }
  const hasTargetedChange =
    batch.playlistItems ||
    batch.rawTypes.has('playlists/updatedPlaylist') ||
    batch.rawTypes.has('playlists/deletedPlaylist');
  if (!hasTargetedChange) return false;
  return batch.playlistTargetIds === null || batch.playlistTargetIds.has(playlistId);
}

export function shouldRefreshPlaylistsPage(batch: DataUpdateBatchSummary): boolean {
  return (
    batch.playlistsCatalog ||
    batch.playlistItems ||
    batch.playlistHistory ||
    batch.playlistFavorites ||
    batch.playlistRediscover ||
    batch.songsStructural ||
    batch.blacklist
  );
}

export interface HomePageRefreshPlan {
  latest: boolean;
  recent: boolean;
  loved: boolean;
  recentArtistsOnly: boolean;
  lovedArtistsOnly: boolean;
}

export function planHomePageRefresh(batch: DataUpdateBatchSummary): HomePageRefreshPlan {
  const latest = batch.songsStructural || batch.blacklist || batch.songLikes;
  const recent =
    batch.playlistHistory || batch.songsStructural || batch.blacklist || batch.songLikes;
  const loved =
    batch.playlistFavorites ||
    batch.songsStructural ||
    batch.blacklist ||
    batch.songListening;
  return {
    latest,
    recent,
    loved,
    recentArtistsOnly: batch.artists && !recent,
    lovedArtistsOnly: batch.artists && !loved
  };
}

export const shouldRefreshArtistsPage = (batch: DataUpdateBatchSummary): boolean => batch.artists;

export const shouldRefreshAlbumsPage = (batch: DataUpdateBatchSummary): boolean => batch.albums;

export const shouldRefreshGenresPage = (batch: DataUpdateBatchSummary): boolean => batch.genres;

export const shouldRefreshCurrentQueue = (batch: DataUpdateBatchSummary): boolean =>
  batch.songsStructural || batch.songLikes || batch.blacklist || batch.queue;

export interface CoalescedLoader {
  /** Launch immediately if idle, or mark in-flight response stale and coalesce into one follow-up. */
  trigger: () => void;
  /** Invalidate any in-flight run and start a fresh run immediately (e.g. sort/filter change). */
  restart: () => void;
  /** Mark any in-flight run stale and drop pending follow-ups without disposing the loader. */
  invalidate: () => void;
  /** Cancel pending follow-ups and ignore all in-flight completions. */
  dispose: () => void;
}

export function createCoalescedLoader(
  run: (isCurrent: () => boolean) => Promise<void>
): CoalescedLoader {
  let activeRunId = 0;
  let currentToken = 0;
  let inFlight = false;
  let pending = false;
  let disposed = false;

  const launch = () => {
    if (disposed) return;
    const runId = ++activeRunId;
    const myToken = ++currentToken;
    inFlight = true;
    pending = false;
    const isCurrent = () => !disposed && myToken === currentToken;
    let promise: Promise<void>;
    try {
      promise = Promise.resolve(run(isCurrent));
    } catch (err) {
      promise = Promise.reject(err);
    }
    promise
      .catch((err) => {
        if (!disposed) console.error(err);
      })
      .finally(() => {
        if (disposed || runId !== activeRunId) return;
        inFlight = false;
        if (pending) launch();
      });
  };

  return {
    trigger() {
      if (disposed) return;
      if (inFlight) {
        currentToken += 1;
        pending = true;
        return;
      }
      launch();
    },
    restart() {
      if (disposed) return;
      pending = false;
      launch();
    },
    invalidate() {
      if (disposed) return;
      pending = false;
      inFlight = false;
      currentToken += 1;
      activeRunId += 1;
    },
    dispose() {
      disposed = true;
      pending = false;
      currentToken += 1;
      activeRunId += 1;
    }
  };
}
