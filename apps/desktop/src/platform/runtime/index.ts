/**
 * The 1.1.9 runtime surface over the Rust core.
 *
 * The api wrappers in `../api` were written against an in-process TypeScript runtime and call it as
 * `getRuntime().method(...)`. In 2.0 every method is a Tauri command answering in the 1.x shape
 * (`src-tauri/src/commands.rs`), so this class only forwards. The user data is the one thing kept
 * here: several wrappers read it synchronously.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { relaunch } from '@tauri-apps/plugin-process';

import { appPreferences } from '../../../package.json';
import {
  SECOND_INSTANCE_EVENT,
  SingleInstanceController,
  tauriEventPort,
  tauriFileArgumentPort,
  tauriWindowPort,
  type ShellEventPort
} from '../shell';

import albumCover from '../../renderer/src/assets/images/webp/album_cover_default.webp';
import artistCover from '../../renderer/src/assets/images/webp/artist_cover_default.webp';
import favoritesCover from '../../renderer/src/assets/images/webp/favorites-playlist-icon.webp';
import genreCover from '../../renderer/src/assets/images/webp/genre-cover-default.webp';
import historyCover from '../../renderer/src/assets/images/webp/history-playlist-icon.webp';
import playlistCover from '../../renderer/src/assets/images/webp/playlist_cover_default.webp';
import rediscoverCover from '../../renderer/src/assets/images/webp/rediscover-playlist-icon.webp';
import songCover from '../../renderer/src/assets/images/webp/song_cover_default.webp';
import { tracked, type ArgList, type Command, type IpcAnswer, type JsonAnswerCommand, type TypedCommand } from '../ipc';
import { NotPortedYetError } from '../api/errors';
import { runFlushHooks } from './flush';
export { registerFlush } from './flush';
import { emitLocal } from '../api/events';
import type { PathBackedAudioPlayerData, PathBackedUpdateSongDataResult } from '../api/binary';
import { getBuildEnvVariable } from '../core/net/buildEnv';
import type { NetworkRepository } from '../core/net/repository';
import { decrypt as decryptCredential } from '../core/secrets/safeStorage';
import type { RecapPeriod, RecapSlide } from '../core/stats/recap';
import type {
  PreparedTournament,
  TournamentDuelSubmission,
  TournamentOverview,
  TournamentSize,
  TournamentState
} from '../core/stats/tournaments';
import type { LyricsRepository } from '../core/lyrics/repository';
import type { PlaySession } from '../../renderer/src/other/listeningDataSession';
import type { LastFMAlbumInfo } from '../../types/last_fm_album_info_api';
import type { LastFMTrackInfoApi } from '../../types/last_fm_api';
import type { SimilarTracksOutput } from '../../types/last_fm_similar_tracks_api';

export class RuntimeNotHydratedError extends Error {
  constructor() {
    super('Nemora runtime was read before hydrateRuntime() completed');
    this.name = 'RuntimeNotHydratedError';
  }
}

export interface RuntimeDiscordActivity {
  details?: string;
  state?: string;
  largeImage?: string;
  largeText?: string;
  smallImage?: string;
  smallText?: string;
  startTimestamp?: number;
  endTimestamp?: number;
  buttons?: { label: string; url: string }[];
}

type Result = { success: boolean; message?: string };

/** What the core made of a play session. */
export interface PlayEvaluation {
  isPlay: boolean;
  isFull: boolean;
  isSkip: boolean;
  heardMs: number;
  scrobble: boolean;
}


/**
 * A command call, typed from Rust (`../ipc`). Commands reject with a string; the view reads
 * `error.message`, as 1.x threw.
 */
function call<K extends TypedCommand>(command: K, ...args: ArgList<K>): Promise<IpcAnswer<K>>;
function call<K extends JsonAnswerCommand, T>(command: K, ...args: ArgList<K>): Promise<T>;
function call(command: Command, args?: Record<string, unknown>): Promise<unknown> {
  return tracked(command, invoke(command, args)).catch((error: unknown) => {
    throw error instanceof Error ? error : new Error(String(error));
  });
}

/** The local calendar day, which day-based statistics are counted in. */
const today = (): string => {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
};

const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

/**
 * 1.x kept the queue, the current song and the duel session in the webview's local storage, by
 * 1.x song id; 2.0 shares that storage (same app identifier) but not the ids. On the first start
 * the core's import maps every old id, and the stored state is rewritten through that map once.
 * While the import is still running the old state is set aside, so the view starts clean instead
 * of failing on ids nothing knows, and the rewritten state comes back with one reload.
 */
const LOCAL_STORAGE_KEY = 'localStorage';
const SET_ASIDE_KEY = 'nemora2:legacyLocalStorage';
const MIGRATED_KEY = 'nemora2:localStorageMigrated';

type LegacyImportState = { running: boolean; songIds: Record<string, string | null> | null };

/** Every string that is an old id becomes the new one; ids with no song left are dropped. */
const remapIds = (value: unknown, ids: Record<string, string | null>): unknown => {
  if (typeof value === 'string') return value in ids ? ids[value] : value;
  if (Array.isArray(value)) {
    return value
      .filter((item) => !(typeof item === 'string' && item in ids && ids[item] === null))
      .map((item) => remapIds(item, ids));
  }
  if (value && typeof value === 'object') {
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, remapIds(v, ids)]));
  }
  return value;
};

const migrateLegacyLocalStorage = async (): Promise<void> => {
  try {
    if (localStorage.getItem(MIGRATED_KEY)) return;
    const state: LegacyImportState = await call('legacy_import_state');
    const stored = localStorage.getItem(SET_ASIDE_KEY) ?? localStorage.getItem(LOCAL_STORAGE_KEY);
    if (state.running) {
      if (stored) localStorage.setItem(SET_ASIDE_KEY, stored);
      localStorage.removeItem(LOCAL_STORAGE_KEY);
      await listen('nemora://legacy-imported', () => {
        void migrateLegacyLocalStorage().then(() => window.location.reload());
      });
      return;
    }
    if (stored && state.songIds) {
      const migrated = remapIds(JSON.parse(stored), state.songIds) as Partial<LocalStorage>;
      // The queue and the current song are only kept where they name a song 2.0 has: state left
      // by another profile names ids no import knows.
      const known = new Set(Object.values(state.songIds).filter((id): id is string => id !== null));
      if (migrated.queue) {
        const { queue, currentSongIndex } = migrated.queue;
        const current = currentSongIndex === null ? undefined : queue[currentSongIndex];
        const kept = queue.filter((id) => known.has(id));
        const index = current ? kept.indexOf(current) : -1;
        // The pre-shuffle order is kept as indexes into the old queue, which no longer line up.
        migrated.queue = {
          ...migrated.queue,
          queue: kept,
          currentSongIndex: index >= 0 ? index : null,
          queueBeforeShuffle: undefined
        };
      }
      const currentSong = migrated.playback?.currentSong;
      if (migrated.playback && currentSong && !known.has(currentSong.songId ?? '')) {
        migrated.playback = { ...migrated.playback, currentSong: { songId: null, stoppedPosition: 0 } };
      }
      localStorage.setItem(LOCAL_STORAGE_KEY, JSON.stringify(migrated));
    }
    localStorage.removeItem(SET_ASIDE_KEY);
    localStorage.setItem(MIGRATED_KEY, new Date().toISOString());
  } catch (error) {
    console.error('The 1.x local storage could not be migrated.', error);
  }
};

export class NemoraRuntime {
  private userData: UserData | undefined;
  private confirmedUserDataJson = new Map<string, string>();
  private userDataInFlight = new Map<string, number>();

  private rememberConfirmedUserData(data: UserData): void {
    this.confirmedUserDataJson.set('recentSearches', JSON.stringify(data.recentSearches ?? []));
  }

  async hydrate(): Promise<void> {
    await migrateLegacyLocalStorage();
    await this.startSingleInstance().catch((error: unknown) =>
      console.error('Opening files from outside was not set up.', error)
    );
    this.userData = await call<'app_hydrate', UserData>('app_hydrate', {
      defaults: {
        song: songCover,
        artist: artistCover,
        album: albumCover,
        genre: genreCover,
        playlist: playlistCover,
        favorites: favoritesCover,
        history: historyCover,
        rediscover: rediscoverCover
      }
    });
    this.rememberConfirmedUserData(this.userData);
    // The core says what changed; the view expects 1.x's batched data events.
    await listen<DataUpdateEventTypes[]>('nemora://data-updated', ({ payload }) => {
      if (payload.includes('userData')) void this.refreshUserData();
      emitLocal(
        'app/dataUpdateEvent',
        payload.map((dataType): DataUpdateEvent => ({ dataType, eventData: [] }))
      );
    });
    // Notifications the core raises for the user, as 1.x's sendMessage.
    await listen<{ code: MessageCodes; data?: MessageToRendererData }>(
      'nemora://message',
      ({ payload }) => emitLocal('app/sendMessageToRendererEvent', payload.code, payload.data)
    );
  }

  isHydrated(): boolean {
    return this.userData !== undefined;
  }

  private async refreshUserData(): Promise<void> {
    this.userData = await call<'user_data_get', UserData>('user_data_get');
    this.rememberConfirmedUserData(this.userData);
  }

  /**
   * Writes reach the core as they happen; what is buffered elsewhere in the view registers here
   * (`registerFlush`) and is awaited before a quit, a reload or a relaunch.
   */
  async flush(): Promise<void> {
    await runFlushHooks();
  }

  // ----- user data -------------------------------------------------------------------------------

  getUserData(): UserData {
    if (!this.userData) throw new RuntimeNotHydratedError();
    return clone(this.userData);
  }

  /** Sets a dotted path (`preferences.autoLaunchApp`) and stores its top-level key. */
  saveUserData(dataType: UserDataTypes, data: unknown): void {
    if (!this.userData) throw new RuntimeNotHydratedError();
    const next = clone(this.userData) as UserData & Record<string, unknown>;
    const segments = dataType.split('.');
    let target: Record<string, unknown> = next;
    for (const segment of segments.slice(0, -1)) {
      const child = target[segment] ?? {};
      if (typeof child !== 'object' || Array.isArray(child)) return;
      target[segment] = child;
      target = child as Record<string, unknown>;
    }
    target[segments.at(-1) ?? dataType] = data;
    this.userData = next;

    const key = segments[0];
    const serialized = key === 'recentSearches' ? JSON.stringify(next[key]) : null;
    const isRedundantConfirmedWrite =
      serialized !== null &&
      (this.userDataInFlight.get(key) ?? 0) === 0 &&
      this.confirmedUserDataJson.get(key) === serialized;

    if (!isRedundantConfirmedWrite) {
      if (serialized !== null) {
        this.userDataInFlight.set(key, (this.userDataInFlight.get(key) ?? 0) + 1);
      }
      void call('user_data_set', { key, value: next[key] })
        .then(() => {
          if (serialized !== null && JSON.stringify((this.userData as Record<string, unknown> | undefined)?.[key]) === serialized) {
            this.confirmedUserDataJson.set(key, serialized);
          }
        })
        .catch((error: unknown) => {
          if (serialized !== null) this.confirmedUserDataJson.delete(key);
          console.error(`Saving the user data "${key}" failed.`, error);
        })
        .finally(() => {
          if (serialized !== null) {
            const left = (this.userDataInFlight.get(key) ?? 1) - 1;
            if (left <= 0) this.userDataInFlight.delete(key);
            else this.userDataInFlight.set(key, left);
          }
        });
    }
    if (dataType === 'preferences.enableDiscordRPC' && data === false) {
      void this.disconnectDiscord().catch(() => undefined);
    }

    const event: DataUpdateEventTypes = dataType.startsWith('windowDiamensions.')
      ? 'userData/windowDiamension'
      : dataType.startsWith('windowPositions.')
        ? 'userData/windowPosition'
        : dataType.startsWith('preferences.')
          ? 'settings/preferences'
          : dataType === 'recentSearches'
            ? 'userData/recentSearches'
            : 'userData';
    emitLocal('app/dataUpdateEvent', [{ dataType: event, eventData: [] }]);
  }

  // ----- songs -----------------------------------------------------------------------------------

  getAllSongs(
    sortType: SongSortTypes = 'aToZ',
    filterType?: SongFilterTypes,
    pagination?: PaginatingData
  ): Promise<PaginatedResult<AudioInfo, SongSortTypes>> {
    return call('library_songs', {
      sortType,
      filterType,
      start: pagination?.start,
      end: pagination?.end,
      today: today()
    });
  }

  getSongKeys(
    sortType: SongSortTypes = 'aToZ',
    filterType?: SongFilterTypes,
    pagination?: PaginatingData
  ): Promise<OrderedSongKeys> {
    return call('library_song_keys', {
      sortType,
      filterType,
      start: pagination?.start,
      end: pagination?.end,
      today: today()
    });
  }

  getLibraryCounts(): Promise<LibraryCounts> {
    return call('library_counts');
  }

  getSongInfo(
    songIds: string[],
    sortType?: SongSortTypes,
    filterType?: SongFilterTypes,
    limit?: number,
    preserveIdOrder = false
  ): Promise<SongData[]> {
    return call('library_song_info', {
      songIds,
      sortType,
      filterType,
      limit,
      preserveIdOrder,
      today: today()
    });
  }

  getSong(songId: string): Promise<PathBackedAudioPlayerData> {
    return call('library_song_for_playback', { songId });
  }

  getListeningData(songIds: string[]): Promise<SongListeningData[]> {
    return call('library_listening', { songIds });
  }

  /** One finished session of the player; the core decides what it counts as. */
  recordPlaySession(session: PlaySession): Promise<PlayEvaluation> {
    return call('play_record', { session });
  }

  async toggleLikeSongs(songIds: string[], like?: boolean): Promise<ToggleLikeSongReturnValue> {
    return call('favorites_toggle', { songIds, like });
  }

  getBlacklist(): Promise<Blacklist> {
    return call('library_blacklist');
  }

  blacklistSongs(ids: string[]): Promise<void> {
    return call('blacklist_songs', { songIds: ids, value: true });
  }

  restoreBlacklistedSongs(ids: string[]): Promise<void> {
    return call('blacklist_songs', { songIds: ids, value: false });
  }

  deleteSongsFromSystem(paths: string[], permanent: boolean): Promise<Result> {
    return call('songs_delete_files', { paths, permanent });
  }

  getSongFromUnknownSource(songPath: string): Promise<PathBackedAudioPlayerData> {
    return call('song_from_path', { path: songPath });
  }

  private singleInstance: SingleInstanceController | undefined;
  private startupSong: PathBackedAudioPlayerData | undefined;
  private capturingStartupSong = false;

  /**
   * Files handed to Nemora ("Open with", a second launch) and the Last.fm sign-in callback. The
   * view asks for a startup song once it is ready; anything later plays at once.
   */
  private async startSingleInstance(): Promise<void> {
    const initialArgv = await call('startup_args').catch(() => [] as string[]);
    const liveDeliveries = new Map<string, number>();
    let draining = true;
    const events: ShellEventPort = {
      listen: async <Payload>(event: string, handler: (payload: Payload) => void) => {
        if (event !== SECOND_INSTANCE_EVENT) return tauriEventPort.listen(event, handler);
        const deliver = handler as unknown as (argv: string[]) => void;
        const unlisten = await tauriEventPort.listen<string[]>(event, (argv) => {
          if (draining) {
            const key = JSON.stringify(argv);
            liveDeliveries.set(key, (liveDeliveries.get(key) ?? 0) + 1);
          }
          deliver(argv);
        });
        // A launch that came before this listener existed was queued by the shell.
        for (const argv of await call('drain_pending_second_instance_args')) {
          const key = JSON.stringify(argv);
          const live = liveDeliveries.get(key) ?? 0;
          if (live > 0) liveDeliveries.set(key, live - 1);
          else deliver(argv);
        }
        draining = false;
        return unlisten;
      }
    };
    this.singleInstance = new SingleInstanceController(
      tauriWindowPort,
      events,
      tauriFileArgumentPort,
      {
        openAuthUri: (uri) => emitLocal('nemora://auth', uri),
        openAudioFile: async (path) => {
          try {
            const song = await this.getSongFromUnknownSource(path);
            if (this.capturingStartupSong && !this.startupSong) this.startupSong = song;
            else emitLocal('app/playSongFromUnknownSource', song);
          } catch (error) {
            console.error(`The file ${path} could not be opened.`, error);
          }
        }
      },
      { supportedMusicExtensions: appPreferences.supportedMusicExtensions, initialArgv }
    );
    await this.singleInstance.start();
  }

  async checkForStartUpSongs(): Promise<PathBackedAudioPlayerData | undefined> {
    if (!this.singleInstance) return undefined;
    this.startupSong = undefined;
    this.capturingStartupSong = true;
    try {
      await this.singleInstance.markRendererReady();
      return this.startupSong;
    } finally {
      this.capturingStartupSong = false;
    }
  }

  // ----- library groups --------------------------------------------------------------------------

  getArtists(
    idsOrNames: string[] = [],
    sortType?: ArtistSortTypes,
    filterType?: ArtistFilterTypes,
    limit = 0
  ): Promise<Artist[]> {
    return call('library_artists', { idsOrNames, sortType, filterType, limit });
  }

  getAlbums(idsOrTitles: string[] = [], sortType?: AlbumSortTypes): Promise<Album[]> {
    return call('library_albums', { idsOrTitles, sortType });
  }

  getGenres(idsOrNames: string[] = [], sortType?: GenreSortTypes): Promise<Genre[]> {
    return call('library_genres', { idsOrNames, sortType });
  }

  getFolders(folderPaths: string[] = [], sortType?: FolderSortTypes): Promise<MusicFolder[]> {
    return call('library_folders', { folderPaths, sortType });
  }

  /**
   * Add music folders' "Choose folders": the folder dialog, as in 1.x, and each folder picked becomes
   * a root the prompt lists (Nemora keeps whole folders, so no subfolders). Cancelled: an empty list
   * and the prompt stays as it was. (It used to answer the folders already added, so a fresh
   * profile, with none, got nothing and the dialog never opened: issue #1.)
   */
  async getFolderStructures(): Promise<FolderStructure[]> {
    const chosen = await openDialog({ directory: true, multiple: true });
    const roots = chosen == null ? [] : Array.isArray(chosen) ? chosen : [chosen];
    const now = new Date();
    return roots.map((path) => ({
      path,
      stats: { lastModifiedDate: now, lastChangedDate: now, fileCreatedDate: now, lastParsedDate: now },
      subFolders: []
    }));
  }

  /** The chosen folders become music folders; subfolder choices are 1.x's and not kept. */
  addSongsFromFolderStructures(
    structures: FolderStructure[],
    _sortType?: SongSortTypes
  ): Promise<SongData[]> {
    return call('folders_add', { paths: structures.map((structure) => structure.path) });
  }

  async resyncSongsLibrary(): Promise<true> {
    await call('library_rescan');
    return true;
  }

  /** 2.0 rescans on start and on demand; watching the folders live comes later. */
  async startLibraryWatcher(options: { reconcile?: boolean } = {}): Promise<void> {
    if (options.reconcile) await call('library_rescan');
  }

  async clearStaleTempArtwork(_startedAt: Date): Promise<void> {}

  removeMusicFolder(folderPath: string): Promise<void> {
    return call('folders_remove', { path: folderPath });
  }

  blacklistFolders(paths: string[]): Promise<void> {
    return call('blacklist_folders', { folderPaths: paths, value: true });
  }

  restoreBlacklistedFolders(paths: string[]): Promise<void> {
    return call('blacklist_folders', { folderPaths: paths, value: false });
  }

  toggleBlacklistedFolders(paths: string[], value?: boolean): Promise<void> {
    return call('blacklist_folders', { folderPaths: paths, value });
  }

  toggleLikeArtists(artistIds: string[], like?: boolean): Promise<ToggleLikeSongReturnValue> {
    return call('artists_toggle_like', { artistIds, like });
  }

  getArtistDuplicates(artistName: string): Promise<Artist[]> {
    return call('artist_duplicates', { artistName });
  }

  resolveArtistDuplicates(
    selectedArtistId: string,
    duplicateIds: string[]
  ): Promise<PathBackedUpdateSongDataResult | undefined> {
    return call('artist_resolve_duplicates', { selectedArtistId, duplicateIds });
  }

  resolveSeparateArtists(
    separateArtistId: string,
    names: string[]
  ): Promise<PathBackedUpdateSongDataResult | undefined> {
    return call('artist_resolve_separate', {
      separateArtistId,
      separateArtistNames: names
    });
  }

  resolveFeaturingArtists(
    songId: string,
    names: string[],
    removeFeatInfoInTitle?: boolean
  ): Promise<PathBackedUpdateSongDataResult | undefined> {
    return call('artist_resolve_featuring', {
      songId,
      featArtistNames: names,
      removeFeatInfoInTitle
    });
  }

  // ----- search ----------------------------------------------------------------------------------

  private historyTimer: ReturnType<typeof setTimeout> | undefined;
  private historySeq = 0;

  cancelPendingSearchHistory(): void {
    this.historySeq += 1;
    if (this.historyTimer !== undefined) {
      clearTimeout(this.historyTimer);
      this.historyTimer = undefined;
    }
  }

  private scheduleSearchHistory(seq: number, value: string): void {
    // As 1.x: a query that stays put for two seconds goes to the top of the recent searches.
    if (seq === this.historySeq && value.trim() !== '') {
      clearTimeout(this.historyTimer);
      this.historyTimer = setTimeout(() => {
        this.historyTimer = undefined;
        if (seq !== this.historySeq) return;
        const recent = this.getUserData().recentSearches.filter((entry) => entry !== value);
        this.saveUserData('recentSearches', [value, ...recent].slice(0, 11));
      }, 2000);
    }
  }

  async search(filter: SearchFilters, value: string, updateHistory = true): Promise<SearchResult> {
    let seq = 0;
    if (updateHistory) {
      this.cancelPendingSearchHistory();
      seq = this.historySeq;
    }
    const result: SearchResult = await call('library_search', { filter, value });
    if (updateHistory) this.scheduleSearchHistory(seq, value);
    return result;
  }

  async searchPreview(
    filter: SearchFilters,
    value: string,
    limits: SearchPreviewLimits,
    updateHistory = true
  ): Promise<SearchResult> {
    let seq = 0;
    if (updateHistory) {
      this.cancelPendingSearchHistory();
      seq = this.historySeq;
    }
    const result: SearchResult = await call('library_search_preview', { filter, value, limits });
    if (updateHistory) this.scheduleSearchHistory(seq, value);
    return result;
  }

  getSearchSongKeys(filter: SearchFilters, value: string): Promise<OrderedSongKeys> {
    return call('library_search_song_keys', { filter, value });
  }

  async clearSearchHistory(searchText: string[] = []): Promise<boolean> {
    this.cancelPendingSearchHistory();
    const recent = this.getUserData().recentSearches;
    this.saveUserData(
      'recentSearches',
      searchText.length === 0 ? [] : recent.filter((entry) => !searchText.includes(entry))
    );
    return true;
  }

  // ----- playlists -------------------------------------------------------------------------------

  getPlaylists(ids?: string[], sortType?: PlaylistSortTypes, mutableOnly?: boolean): Promise<Playlist[]> {
    return call('library_playlists', { ids, sortType, mutableOnly });
  }

  addNewPlaylist(
    name: string,
    songIds?: string[],
    artworkPath?: string
  ): Promise<{ success: boolean; message?: string; playlist?: Playlist }> {
    return call('playlist_create', { name, songIds, artworkPath });
  }

  addSongsToPlaylist(
    playlistId: string,
    songIds: string[]
  ): Promise<{ playlistId: string; added: number; alreadyPresent: number }> {
    return call('playlist_add_songs', { playlistId, songIds });
  }

  addPlaylistArtwork(playlistId: string, artworkPath: string): Promise<ArtworkPaths | undefined> {
    return call('playlist_set_artwork', { playlistId, path: artworkPath });
  }

  renamePlaylist(playlistId: string, newName: string): Promise<void> {
    return call('playlist_rename', { playlistId, name: newName });
  }

  removePlaylists(ids: string[]): Promise<boolean> {
    return call('playlist_remove', { playlistIds: ids });
  }

  removeSongFromPlaylist(playlistId: string, songId: string): Promise<Result> {
    return call('playlist_remove_song', { playlistId, songId });
  }

  async importPlaylist(): Promise<void> {
    const path = await openDialog({
      title: 'Select a Destination where your M3U8 file is',
      filters: [
        { name: 'M3U8 Files', extensions: ['m3u8', 'm3u'] },
        { name: 'All Files', extensions: ['*'] }
      ]
    });
    if (typeof path !== 'string') {
      emitLocal('app/sendMessageToRendererEvent', 'DESTINATION_NOT_SELECTED');
      return;
    }
    await call('playlist_import', { path });
  }

  async exportPlaylist(id: string): Promise<void> {
    const [playlist] = await this.getPlaylists([id]);
    const name = playlist?.name ?? 'playlist';
    const path = await saveDialog({
      title: `Select the destination to save '${name}' playlist`,
      defaultPath: `${name}.m3u8`,
      filters: [{ name: 'M3U8 Files', extensions: ['m3u8'] }]
    });
    if (typeof path !== 'string') {
      emitLocal('app/sendMessageToRendererEvent', 'DESTINATION_NOT_SELECTED');
      return;
    }
    await call('playlist_export', { playlistId: id, path });
  }

  /** Full-size covers: they are composed into the large multi-cover cards. */
  async getMultipleArtworkPaths(songIds: string[]): Promise<string[]> {
    const songs = await this.getSongInfo(songIds, undefined, undefined, 0, true);
    return songs.map((song) => song.artworkPaths.artworkPath);
  }

  clearHistory(): Promise<Result> {
    return call('history_clear', { now: Date.now() });
  }

  refreshRediscover(thresholdDays?: number): Promise<{ count: number }> {
    return call('rediscover_refresh', { thresholdDays, today: today() });
  }

  // ----- tierlists and shuffle -------------------------------------------------------------------

  getTierlists(ids?: string[], sortType?: TierlistSortTypes): Promise<SavableTierlist[]> {
    return call('tierlists_list', { ids, sortType });
  }

  addTierlist(
    name: string,
    sourcePlaylistIds?: string[],
    labelMode?: TierlistLabelMode,
    sourceFolderPaths?: string[]
  ): Promise<{ success: boolean; message?: string; tierlist?: SavableTierlist }> {
    return call('tierlist_add', { name, sourcePlaylistIds, labelMode, sourceFolderPaths });
  }

  saveTierlist(value: SavableTierlist): Promise<Result> {
    return call('tierlist_save', { tierlist: value });
  }

  removeTierlists(ids: string[]): Promise<Result> {
    return call('tierlists_remove', { ids });
  }

  createTierlistArtworks(songIds: string[]): Promise<Record<string, string>> {
    return call('tierlist_artworks', { songIds });
  }

  async getMegaShuffleWeights(ids: string[], intensity?: number): Promise<Record<string, number>> {
    return (await this.getMegaShuffleData(ids, intensity)).weights;
  }

  getMegaShuffleData(
    ids: string[],
    intensity?: number,
    options?: { options?: ShuffleOptions; steering?: ShuffleSteering }
  ): Promise<MegaShuffleData> {
    return call('shuffle_data', { songIds: ids, intensity, ...options });
  }

  explainShuffle(
    ids: string[],
    intensity?: number,
    options?: ShuffleOptions
  ): Promise<Record<string, ShuffleExplanation>> {
    return call('shuffle_explain', { songIds: ids, intensity, options });
  }

  // ----- statistics, ELO, Song Guessr ------------------------------------------------------------

  getStats(timeRange: StatsTimeRange): Promise<StatsData> {
    return call('stats_dashboard', { timeRange, today: today() });
  }

  getRecap(period: RecapPeriod): Promise<RecapSlide[]> {
    return call('stats_recap', { period, utcOffsetMin: -new Date().getTimezoneOffset() });
  }

  async exportStats(options?: { tierShuffleIntensity?: number }): Promise<Result> {
    const path = await saveDialog({
      title: 'Export Stats',
      defaultPath: `Nemora Stats Export - ${today()}.json`,
      filters: [{ name: 'JSON', extensions: ['json'] }]
    });
    if (typeof path !== 'string') return { success: false };
    return call('stats_export', {
      path,
      tierShuffleIntensity: options?.tierShuffleIntensity,
      now: Date.now()
    });
  }

  /** Exports merge by maximum per device and day, so the merge mode has nothing left to choose. */
  async importStats(_mergeMode: StatsMergeMode, source: StatsImportSource): Promise<StatsImportReport> {
    const empty = { matchedSongs: 0, unmatchedSongs: 0, mergedListens: 0, eloMerged: false };
    if (source === 'folder') {
      return { ...empty, success: false, message: 'Nora export folders are not imported by Nemora 2.0.' };
    }
    const path = await openDialog({
      title: 'Import Stats',
      filters: [{ name: 'JSON', extensions: ['json'] }]
    });
    if (typeof path !== 'string') return { ...empty, success: false };
    return call('stats_import', { path });
  }

  getDuelPair(pinnedSongId?: string, teach?: boolean): Promise<DuelPair | null> {
    return call('duel_pair', { pinnedSongId, teach });
  }

  /** PLAN/15 T2: tier suggestions, and applying or dismissing one. */
  getTierSuggestions(): Promise<TierSuggestion[]> {
    return call('tier_suggestions');
  }

  applyTierSuggestion(tierlistId: string, songId: string, to: number): Promise<boolean> {
    return call('tier_suggestion_apply', { tierlistId, songId, to });
  }

  dismissTierSuggestion(tierlistId: string, songId: string, to: number): Promise<void> {
    return call('tier_suggestion_dismiss', { tierlistId, songId, to });
  }

  /** Versions (PLAN/18 D6): make one of a song; answers the new row's view id. */
  versionCreate(songId: string, version: Omit<SongVersion, 'id' | 'songId'>): Promise<string> {
    return call('version_create', { songId, version });
  }

  versionRename(versionId: number, name: string): Promise<void> {
    return call('version_rename', { versionId, name });
  }

  versionUpdate(versionId: number, sound: Omit<SongVersion, 'id' | 'songId'>): Promise<void> {
    return call('version_update', { versionId, sound });
  }

  versionRemove(versionId: number): Promise<void> {
    return call('version_remove', { versionId });
  }

  /** Skips in context (PLAN/16): the last week's skips counted and ignored, and the session now. */
  skipContext(): Promise<SkipContext> {
    return call('skip_context');
  }

  /** Energy flow's background measuring (PLAN/15 C2): starts it, stops it or only asks how far it got. */
  energyAnalysis(start?: boolean): Promise<EnergyAnalysis> {
    return call('energy_analysis', { start });
  }

  selectDuelAnchor(candidates: DuelAnchorCandidate[], excluded?: string[]): Promise<string | null> {
    return call('duel_select_anchor', { candidates, excluded });
  }

  getDuelPairByIds(songAId: string, songBId: string): Promise<DuelPair | null> {
    return call('duel_pair_by_ids', { songAId, songBId });
  }

  recordDuelSkip(songAId: string, songBId: string, reason?: DuelSkipReason): Promise<void> {
    return call('duel_skip', { songAId, songBId, reason });
  }

  submitDuelResult(songAId: string, songBId: string, winnerId: string): Promise<DuelResult> {
    return call('duel_submit', { songAId, songBId, winnerId });
  }

  startTournament(size: TournamentSize): Promise<TournamentState> {
    return call('tournament_start', { size });
  }

  async resumeTournament(): Promise<PreparedTournament | undefined> {
    const prepared: PreparedTournament | null = await call('tournament_resume');
    return prepared ?? undefined;
  }

  getTournamentOverview(): Promise<TournamentOverview> {
    return call('tournament_overview');
  }

  submitTournamentDuel(matchId: string, winnerSongId: string): Promise<TournamentDuelSubmission> {
    return call('tournament_submit', { matchId, winnerSongId });
  }

  getSongGuessrRound(options: SongGuessrRoundOptions): Promise<SongGuessrRound | null> {
    return call('guessr_round', { options });
  }

  searchSongGuessrCandidates(
    query: string,
    limit?: number,
    offset?: number
  ): Promise<SongGuessrSearchResult> {
    return call('guessr_search', { query, limit, offset });
  }

  getSongGuessrPools(): Promise<SongGuessrPoolOption[]> {
    return call('guessr_pools');
  }

  /** A song's favourite moments (PLAN/15 M2, G2): [position ms, times], most visited first. */
  getSongMoments(songId: string): Promise<[number, number][]> {
    return call('song_moments', { songId });
  }

  /** One finished round about one song, for Smart Shuffle's memory (PLAN/15 D2). */
  recordSongGuessrRound(songId: string, attempts: number | null, poolKind?: string): Promise<void> {
    return call('guessr_record', { songId, attempts, poolKind });
  }

  // ----- lyrics ----------------------------------------------------------------------------------

  /**
   * Found lyrics are always kept in the library by the core, so 1.x's "save automatically"
   * choice has nothing left to decide.
   */
  async getSongLyrics(
    songInfo: LyricsRequestTrackInfo,
    lyricsType?: LyricsTypes,
    lyricsRequestType?: LyricsRequestTypes,
    _saveLyricsAutomatically?: AutomaticallySaveLyricsTypes
  ): Promise<SongLyrics | undefined> {
    const { default: getSongLyrics } = await import('../core/lyrics/getSongLyrics');
    return getSongLyrics(songInfo, lyricsType, lyricsRequestType);
  }

  /** What the 1.x lyrics helpers (translation, romanisation) need from the app. */
  private lyricsRepository(): LyricsRepository {
    const unused = (name: string) => () => Promise.reject(new NotPortedYetError(name));
    return {
      getUserData: () => this.getUserData(),
      sendMessage: ({ messageCode, data }) =>
        emitLocal('app/sendMessageToRendererEvent', messageCode, data),
      emitDataUpdate: (dataType) =>
        emitLocal('app/dataUpdateEvent', [{ dataType, eventData: [] }]),
      readEmbeddedLyrics: unused('readEmbeddedLyrics'),
      writeEmbeddedLyrics: unused('writeEmbeddedLyrics'),
      decrypt: unused('decrypt'),
      searchUnsyncedLyrics: unused('searchUnsyncedLyrics')
    };
  }

  async getTranslatedLyrics(languageCode: LanguageCodes): Promise<SongLyrics | undefined> {
    const { default: translate } = await import('../core/lyrics/getTranslatedLyrics');
    return translate(this.lyricsRepository(), String(languageCode));
  }

  async romanizeLyrics(): Promise<SongLyrics | undefined> {
    const { default: romanize } = await import('../core/lyrics/romanizeLyrics');
    return romanize(this.lyricsRepository());
  }

  async convertLyricsToPinyin(): Promise<SongLyrics | undefined> {
    const { default: toPinyin } = await import('../core/lyrics/convertToPinyin');
    return toPinyin(this.lyricsRepository());
  }

  async convertLyricsToRomaja(): Promise<SongLyrics | undefined> {
    const { default: toRomaja } = await import('../core/lyrics/convertToRomaja');
    return toRomaja(this.lyricsRepository());
  }

  async resetLyrics(): Promise<SongLyrics | undefined> {
    const { default: reset } = await import('../core/lyrics/resetLyrics');
    return reset(this.lyricsRepository());
  }

  /** The user's lyrics go into the library, not into the file, and sync from there. */
  async saveLyrics(songPath: string, text: SongLyrics): Promise<unknown> {
    const { toLrc, updateCachedLyrics } = await import('../core/lyrics/getSongLyrics');
    const saved = await call('lyrics_save', { path: songPath, text: toLrc(text) });
    if (saved) await updateCachedLyrics(() => text);
    return saved;
  }

  // ----- tags and artwork ------------------------------------------------------------------------

  getSongTags(songIdOrPath: string, isKnownSource: boolean): Promise<SongTags> {
    return call('tags_get', { songIdOrPath, isKnownSource });
  }

  /** The audio is never rewritten, so the song keeps its id and statistics. */
  updateSongId3Tags(
    songIdOrPath: string,
    tags: SongTags,
    _sendUpdatedData: boolean,
    isKnownSource: boolean
  ): Promise<PathBackedUpdateSongDataResult> {
    return call('tags_update', { songIdOrPath, tags, isKnownSource });
  }

  async reParseSong(songPath: string): Promise<SavableSongData | undefined> {
    const reparsed: SavableSongData | null = await call('song_reparse', { path: songPath });
    return reparsed ?? undefined;
  }

  async healSongForPlayback(_songId: string): Promise<boolean> {
    return false;
  }

  async isMetadataUpdatesPending(_songPath: string): Promise<boolean> {
    return false;
  }

  saveArtwork(source: string, destination: string): Promise<void> {
    return call('artwork_save', { source, destination });
  }

  /** Covers are thumbnailed and coloured by the scan. */
  async generatePalettes(): Promise<void> {}

  // ----- network ---------------------------------------------------------------------------------

  /**
   * The 1.x network modules (Last.fm, Deezer, iTunes) read a synchronous catalog. They get a
   * snapshot of what one call needs, taken from the core just before it.
   */
  private async networkRepository(
    need: { songIds?: string[]; allSongs?: boolean; albumIds?: string[]; allArtists?: boolean } = {}
  ): Promise<NetworkRepository> {
    const songs: SongData[] = need.allSongs
      ? await this.getSongInfo(
          (await this.getAllSongs('aToZ')).data.map((song) => song.songId),
          undefined,
          undefined,
          0,
          true
        )
      : need.songIds?.length
        ? await this.getSongInfo(need.songIds, undefined, undefined, 0, true)
        : [];
    const albums = need.albumIds?.length ? await this.getAlbums(need.albumIds) : [];
    const artists = need.allArtists ? await this.getArtists() : [];
    const blacklist = await this.getBlacklist();
    const artworkBySong = new Map(songs.map((song) => [song.songId, song.artworkPaths]));
    const defaultPaths = (path: string): ArtworkPaths => ({
      isDefaultArtwork: true,
      artworkPath: path,
      optimizedArtworkPath: path
    });
    const onlineBefore = new Map(artists.map((artist) => [artist.artistId, artist.onlineArtworkPaths]));
    return {
      getSongs: () => songs,
      getAlbums: () => albums,
      getArtists: () => artists,
      setArtists: (changed) => {
        for (const artist of changed) {
          if (artist.onlineArtworkPaths && !onlineBefore.get(artist.artistId)) {
            void call('artist_set_online_artworks', {
              artistId: artist.artistId,
              artworks: artist.onlineArtworkPaths
            }).catch((error: unknown) => console.error('Artist pictures were not kept.', error));
          }
        }
      },
      getUserData: () => this.getUserData(),
      getSongsOutsideLibrary: () => [],
      getBlacklist: () => blacklist,
      getSongArtworkPath: (songId) => artworkBySong.get(songId) ?? defaultPaths(songCover),
      getArtistArtworkPath: () => defaultPaths(artistCover),
      getAlbumArtworkPath: () => defaultPaths(albumCover),
      getSelectedPaletteData: () => undefined,
      generatePalette: async () => undefined as unknown as PaletteData,
      decrypt: (encrypted) => decryptCredential(encrypted),
      emitDataUpdate: (dataType) => emitLocal('app/dataUpdateEvent', [{ dataType, eventData: [] }])
    };
  }

  async getAlbumInfoFromLastFM(albumId: string): Promise<LastFMAlbumInfo | undefined> {
    const [album] = await this.getAlbums([albumId]);
    if (!album) return undefined;
    const { default: getAlbumInfo } = await import('../core/net/lastFm/getAlbumInfoFromLastFM');
    const repository = await this.networkRepository({
      albumIds: [albumId],
      songIds: album.songs.map((song) => song.songId)
    });
    return getAlbumInfo(repository, albumId);
  }

  async getSimilarTracks(songId: string): Promise<SimilarTracksOutput> {
    const { default: getSimilar } = await import('../core/net/lastFm/getSimilarTracks');
    return getSimilar(await this.networkRepository({ allSongs: true }), songId);
  }

  async getArtistArtwork(artistId: string): Promise<ArtistInfoFromNet | undefined> {
    const { default: getArtistInfo } = await import('../core/net/getArtistInfoFromNet');
    return getArtistInfo(await this.networkRepository({ allArtists: true }), artistId);
  }

  async searchSongMetadata(title: string, artists: string[]): Promise<SongMetadataResultFromInternet[]> {
    const { searchSongMetadataResultsInInternet } = await import('../core/net/fetchSongMetadataFromInternet');
    return searchSongMetadataResultsInInternet(title, artists) as unknown as Promise<
      SongMetadataResultFromInternet[]
    >;
  }

  /** The view passes (source, source id) through 1.x's misnamed (title, artists) parameters. */
  async fetchSongMetadata(source: string, sourceId: string[]): Promise<SongMetadataResultFromInternet[]> {
    const { fetchSongMetadataFromInternet } = await import('../core/net/fetchSongMetadataFromInternet');
    return fetchSongMetadataFromInternet(
      source as SongMetadataSource,
      sourceId as unknown as string
    ) as unknown as Promise<SongMetadataResultFromInternet[]>;
  }

  async fetchSongInfo(title: string, artists: string[]): Promise<LastFMTrackInfoApi | undefined> {
    const { default: fetchSongInfo } = await import('../core/net/fetchSongInfoFromLastFM');
    return fetchSongInfo(title, artists);
  }

  // ----- app and system --------------------------------------------------------------------------

  async revealSongInFileExplorer(songId: string): Promise<void> {
    const [song] = await this.getSongInfo([songId]);
    if (!song?.path) {
      emitLocal('app/sendMessageToRendererEvent', 'OPEN_SONG_IN_EXPLORER_FAILED');
      return;
    }
    await call('reveal_song_in_file_explorer', { path: song.path });
  }

  revealFolderInFileExplorer(path: string): Promise<void> {
    return call('reveal_folder_in_file_explorer', { path });
  }

  openLogFile(): Promise<void> {
    return call('open_log_file');
  }

  async getStorageUsage(forceRefresh = false): Promise<StorageMetrics | undefined> {
    if (!forceRefresh) return this.getUserData().storageMetrics;
    const metrics: StorageMetrics = await call('storage_usage');
    if (this.userData) this.userData = { ...this.userData, storageMetrics: metrics };
    return metrics;
  }

  async toggleAutoLaunch(enabled: boolean): Promise<void> {
    await call('toggle_auto_launch', { enabled });
    this.saveUserData('preferences.autoLaunchApp', enabled);
  }

  openDevTools(): Promise<void> {
    return call('open_devtools');
  }

  stopScreenSleeping(): Promise<void> {
    return call('stop_screen_sleeping');
  }

  allowScreenSleeping(): Promise<void> {
    return call('allow_screen_sleeping');
  }

  getDiscordClientId(): string | undefined {
    return getBuildEnvVariable('MAIN_VITE_DISCORD_CLIENT_ID');
  }

  async setDiscordActivity(activity: RuntimeDiscordActivity): Promise<void> {
    const clientId = this.getDiscordClientId();
    if (!clientId) throw new Error('Discord Client ID not found.');
    await call('discord_connect', { clientId });
    await call('discord_set_activity', { activity });
  }

  disconnectDiscord(): Promise<void> {
    return call('discord_disconnect');
  }

  /** A backup: a consistent copy of the library database and this window's local storage. */
  async exportAppData(localStorageData: string): Promise<void> {
    const folder = await openDialog({ title: 'Select a Destination to Export App Data', directory: true });
    if (typeof folder !== 'string') throw new Error('PROMPT_CLOSED_BEFORE_INPUT');
    await call('appdata_export', { folder, localStorage: localStorageData });
  }

  /** Restores a backup at the next start; the local storage it carries comes back now. */
  async importAppData(): Promise<void | LocalStorage> {
    const folder = await openDialog({ title: 'Select the folder of a Nemora backup', directory: true });
    if (typeof folder !== 'string') throw new Error('PROMPT_CLOSED_BEFORE_INPUT');
    const localStorage = await call('appdata_import', { folder });
    emitLocal('app/sendMessageToRendererEvent', 'APPDATA_IMPORT_SUCCESS_WITH_PENDING_RESTART');
    return localStorage ? (JSON.parse(localStorage) as LocalStorage) : undefined;
  }

  /** The next start opens an empty library; the current one is kept aside, not deleted. */
  async resetApplicationData(): Promise<void> {
    await call('appdata_reset');
    window.localStorage.clear();
    await relaunch();
  }
}

let runtime: NemoraRuntime | undefined;
let hydration: Promise<NemoraRuntime> | undefined;

export async function hydrateRuntime(): Promise<NemoraRuntime> {
  if (runtime?.isHydrated()) return runtime;
  hydration ??= (async () => {
    const created = new NemoraRuntime();
    await created.hydrate();
    runtime = created;
    return created;
  })().catch((error: unknown) => {
    hydration = undefined;
    throw error;
  });
  return hydration;
}

export function getRuntime(): NemoraRuntime {
  if (!runtime?.isHydrated()) throw new RuntimeNotHydratedError();
  return runtime;
}
