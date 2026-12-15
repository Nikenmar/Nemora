/*
 * Oracle: how the web view turns the core's change notices into "what to read again" (3.0.5,
 * `other/dataUpdateBatches.ts`, copied unchanged into tools/oracle/events/), for the Rust port
 * (crates/nemora-app/tests/events_oracle.rs). Regenerate with
 * `tools/oracle/run.ps1 -Name events -Old E:\NemoraReborn\apps\desktop`.
 *
 * Batches: every data type alone, then random mixes, with and without the ids some events name.
 * Loaders: random sequences of trigger, restart, invalidate, dispose and the end of a run (which
 * may fail), with the runs started and, after every step, which of them are still current.
 */
import * as batches from './events/dataUpdateBatches';

// mulberry32: only generates the inputs.
const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261217);
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];

const TYPES = (
  'songs songs/newSong songs/updatedSong songs/deletedSong songs/artworks songs/palette songs/listeningData ' +
  'songs/listeningData/fullSongListens songs/listeningData/skips songs/listeningData/listens ' +
  'songs/listeningData/inNoOfPlaylists songs/likes songs/lyrics artists artists/likes artists/newArtist ' +
  'artists/updatedArtist artists/deletedArtist artists/artworks albums albums/newAlbum albums/updatedAlbum ' +
  'albums/deletedAlbum genres genres/newGenre genres/updatedGenre genres/deletedGenre genres/backgroundColor ' +
  'playlists playlists/newPlaylist playlists/updatedPlaylist playlists/deletedPlaylist playlists/history ' +
  'playlists/favorites playlists/rediscover playlists/newSong playlists/deletedSong userData userData/theme ' +
  'userData/currentSong userData/recentlyPlayedSongs userData/volume userData/queue userData/musicFolder ' +
  'userData/windowPosition userData/windowDiamension userData/recentSearches userData/sortingStates ' +
  'settings/preferences blacklist blacklist/songBlacklist blacklist/folderBlacklist tierlists ' +
  'tierlists/newTierlist tierlists/updatedTierlist tierlists/deletedTierlist eloDuels'
).split(' ');
const SORTS = ['aToZ', 'dateAddedAscending', 'allTimeMostListened', 'allTimeLeastListened', 'monthlyMostListened', 'monthlyLeastListened'];
const PLAYLISTS = ['History', 'Favorites', 'Rediscover', 'p1', 'p2'];

type Event = { dataType: string; ids: string[] };
const batchCase = (events: Event[]) => {
  const batch = batches.parseDataUpdateBatch(
    events.map(({ dataType, ids }) => ({ dataType, eventData: ids.length > 0 ? [{ data: ids }] : [] })) as never
  );
  const { rawTypes, playlistTargetIds, ...flags } = batch;
  return {
    events,
    rawTypes: [...rawTypes],
    targets: playlistTargetIds && [...playlistTargetIds],
    flags: Object.entries(flags).filter(([, on]) => on).map(([name]) => name),
    songsPage: SORTS.filter((sort) => batches.shouldRefreshSongsPage(batch, sort as never)),
    playlist: PLAYLISTS.filter((id) => batches.shouldRefreshPlaylist(batch, id)),
    playlistsPage: batches.shouldRefreshPlaylistsPage(batch),
    home: Object.entries(batches.planHomePageRefresh(batch)).filter(([, on]) => on).map(([name]) => name),
    artistsPage: batches.shouldRefreshArtistsPage(batch),
    albumsPage: batches.shouldRefreshAlbumsPage(batch),
    genresPage: batches.shouldRefreshGenresPage(batch),
    currentQueue: batches.shouldRefreshCurrentQueue(batch)
  };
};

const settle = () => new Promise<void>((resolve) => setImmediate(resolve));
const loaderCase = async () => {
  const runs: { isCurrent: () => boolean; end: (failed: boolean) => void; ended: boolean }[] = [];
  const loader = batches.createCoalescedLoader(
    (isCurrent) =>
      new Promise<void>((resolve, reject) => {
        runs.push({ isCurrent, ended: false, end: (failed) => (failed ? reject(new Error('failed')) : resolve()) });
      })
  );
  const steps: unknown[] = [];
  for (let i = 0, n = 4 + int(14); i < n; i += 1) {
    const open = runs.map((run, at) => ({ run, at })).filter(({ run }) => !run.ended);
    let op: string;
    let run: number | undefined;
    if (open.length > 0 && prng() < 0.45) {
      const chosen = pick(open);
      run = chosen.at;
      op = prng() < 0.25 ? 'fail' : 'end';
      chosen.run.ended = true;
      chosen.run.end(op === 'fail');
      await settle();
    } else {
      op = pick(['trigger', 'trigger', 'trigger', 'trigger', 'restart', 'restart', 'invalidate', ...(i > 6 ? ['dispose'] : [])]);
      loader[op as 'trigger']();
    }
    steps.push({ op, run, started: runs.length, current: runs.map((r, at) => (r.isCurrent() ? at : -1)).filter((at) => at >= 0) });
  }
  return steps;
};

const main = async () => {
  console.error = () => undefined; // a failed run is reported there
  const cases = TYPES.map((dataType) => batchCase([{ dataType, ids: [] }]));
  cases.push(batchCase([]));
  for (let i = 0; i < 500; i += 1)
    cases.push(
      batchCase(
        Array.from({ length: 1 + int(4) }, () => ({
          dataType: prng() < 0.4 ? pick(TYPES.filter((t) => t.startsWith('playlists/'))) : pick(TYPES),
          ids: prng() < 0.5 ? Array.from({ length: 1 + int(2) }, () => pick(['p1', 'p2', 'p3', ''])) : []
        }))
      )
    );
  const loaders: unknown[] = [];
  for (let i = 0; i < 300; i += 1) loaders.push(await loaderCase());
  process.stdout.write(JSON.stringify({ batches: cases, loaders }));
};
void main();
