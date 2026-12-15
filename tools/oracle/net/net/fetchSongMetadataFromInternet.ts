import type { AppleITunesMusicAPI } from '../../../types/apple_itunes_music_api';
import type { LastFMHitCache, LastFMTrackInfoApi } from '../../../types/last_fm_api';

import type { DeezerTrackDataAPI, DeezerTrackResultsAPI } from '../../../types/deezer_api';
import { getBuildEnvVariable } from './buildEnv';
import { logger } from './logger';

const resultsController = new AbortController();
const metadataController = new AbortController();

const ITUNES_API_URL = 'https://itunes.apple.com/';
let itunesHitsCache: SongMetadataResultFromInternet[] = [];

async function fetchSongMetadataResultsFromITunes(
  songTitle: string,
  songArtist?: string
): Promise<SongMetadataResultFromInternet[]> {
  const url = new URL('/search', ITUNES_API_URL);
  url.searchParams.set('media', 'music');
  // NATIVE: without an artist 3.0.5 searched for the word "undefined" too.
  url.searchParams.set('term', songArtist ? `${songTitle} ${songArtist}` : songTitle);

  const res = await fetch(url, { signal: resultsController.signal });

  if (res.ok) {
    itunesHitsCache = [];
    const data = (await res.json()) as AppleITunesMusicAPI;
    if (!data?.errorMessage && data?.resultCount && data?.resultCount > 0 && data?.results) {
      const { results } = data;
      const outputResults: SongMetadataResultFromInternet[] = [];

      for (let i = 0; i < results.length; i += 1) {
        const result = results[i];

        const metadata: SongMetadataResultFromInternet = {
          title: result.trackName,
          artists: [result.artistName],
          artworkPaths: [result.artworkUrl100],
          genres: [result.primaryGenreName],
          duration: result.trackTimeMillis / 1000,
          releasedYear: new Date(result.releaseDate).getFullYear(),
          source: 'ITUNES',
          sourceId: result.trackId.toString()
        };
        const highResArtwork = result?.artworkUrl100?.replace(/\d+x\d+\w*/, '1000x1000bb');
        if (highResArtwork) metadata.artworkPaths.push(highResArtwork);

        outputResults.push(metadata);
      }

      itunesHitsCache = outputResults;
      return outputResults;
    }
    if (data?.errorMessage) throw new Error(data.errorMessage);
    return [];
  }
  logger.error('Failed to fetch song metadata results from iTunes', {
    status: res.status,
    statusText: res.statusText
  });
  throw new Error(`iTunes metadata request failed with status ${res.status}.`);
}

const fetchSongMetadataFromItunes = (sourceId: string) => {
  for (let i = 0; i < itunesHitsCache.length; i += 1) {
    const hit = itunesHitsCache[i];
    if (hit.sourceId === sourceId) return hit;
  }

  logger.warn(`No hit found for the given sourceId.`, { sourceId });
  return undefined;
};

const LAST_FM_API_URL = 'http://ws.audioscrobbler.com/2.0/';
const lastFMHitCache = { id: '' } as LastFMHitCache;

async function fetchSongMetadataResultsFromLastFM(
  songTitle: string,
  songArtist?: string
): Promise<SongMetadataResultFromInternet[]> {
  const LAST_FM_API_KEY = getBuildEnvVariable('MAIN_VITE_LAST_FM_API_KEY');

  if (typeof LAST_FM_API_KEY !== 'string') {
    logger.error('LAST_FM_API_KEY not found.', { LAST_FM_API_KEY });
    throw new Error('LAST_FM_API_KEY not found');
  }

  const url = new URL(LAST_FM_API_URL);
  url.searchParams.set('method', 'track.getInfo');
  url.searchParams.set('format', 'json');
  url.searchParams.set('api_key', LAST_FM_API_KEY);
  url.searchParams.set('track', songTitle);
  if (songArtist) url.searchParams.set('artist', songArtist);

  const res = await fetch(url, { signal: resultsController.signal });

  if (res.ok) {
    const data = (await res.json()) as LastFMTrackInfoApi;

    if ('track' in data) {
      const { track } = data;
      const result: SongMetadataResultFromInternet = {
        title: track.name,
        artists: [track.artist.name],
        artworkPaths: track?.album?.image.map((x) => x['#text']) ?? [],
        album: track?.album?.title || 'Unknown Album Title',
        genres: track?.toptags?.tag ? track?.toptags?.tag.map((x) => x.name) : [],
        source: 'LAST_FM',
        // LastFM api isn't working as expected to provide searching for multiple hits.
        sourceId: track.name
      };

      lastFMHitCache.id = track.name;
      lastFMHitCache.data = result;

      return [result];
    }
  }

  if (res.ok) return [];

  logger.warn('Failed to fetch song metadata results from LastFM.', {
    status: res.status,
    statusText: res.statusText
  });
  throw new Error(`LastFM metadata request failed with status ${res.status}.`);
}

const DEEZER_BASE_URL = 'https://api.deezer.com';

async function searchSongMetadataResultsInDeezer(
  songTitle: string,
  songArtists?: string
): Promise<SongMetadataResultFromInternet[]> {
  const query = `track:"${songTitle}"${songArtists ? ` artist:"${songArtists}"` : ''}`;

  const url = new URL('/search', DEEZER_BASE_URL);
  url.searchParams.set('q', query);

  const res = await fetch(url, { signal: resultsController.signal });

  if (res.ok) {
    const data = (await res.json()) as DeezerTrackResultsAPI;
    if (data.data.length > 0) {
      const { data: hits } = data;
      const results = [] as SongMetadataResultFromInternet[];
      if (Array.isArray(hits) && hits.length > 0) {
        for (let i = 0; i < hits.length; i += 1) {
          if (hits[i].type === 'track') {
            const { id, title, artist, album, duration } = hits[i];
            results.push({
              title: title || 'Unknown Title',
              artists: artist ? [artist.name] : [],
              artworkPaths: [
                ...[
                  album?.cover,
                  album?.cover_big,
                  album?.cover_medium,
                  album?.cover_small,
                  album?.cover_xl
                ].filter((x) => x),
                ...[
                  artist?.picture,
                  artist?.picture_big,
                  artist?.picture_medium,
                  artist?.picture_small,
                  artist?.picture_xl
                ].filter((x) => x)
              ],
              duration,
              source: 'DEEZER',
              sourceId: id.toString()
            });
          }
        }
      }
      return results;
    }
    return [];
  }
  logger.warn(`Failed to fetch song metadata results from Deezer`, {
    status: res.status,
    statusText: res.statusText
  });
  throw new Error(`Deezer metadata request failed with status ${res.status}.`);
}

export class MetadataProvidersUnavailableError extends Error {
  constructor() {
    super('All metadata providers failed.');
    this.name = 'MetadataProvidersUnavailableError';
  }
}

async function fetchSongMetadataFromDeezer(
  deezerSongId: string
): Promise<SongMetadataResultFromInternet | undefined> {
  const url = new URL(`/track/${deezerSongId}`, DEEZER_BASE_URL);

  const res = await fetch(url, { signal: metadataController.signal });

  if (res.ok) {
    const data = (await res.json()) as DeezerTrackDataAPI;
    if (data) {
      const { title, contributors, album, release_date, id } = data;
      return {
        title: title || 'Unknown Title',
        artists: contributors.map((x) => x.name).filter((x) => x),
        artworkPaths: [
          ...[
            album?.cover,
            album?.cover_big,
            album?.cover_medium,
            album?.cover_small,
            album?.cover_xl
          ].filter((x) => x),
          ...contributors
            .map((contributor) => [
              contributor?.picture,
              contributor?.picture_big,
              contributor?.picture_medium,
              contributor?.picture_small,
              contributor?.picture_xl
            ])
            .flat(5)
            .filter((x) => x)
        ],
        album: album?.title || 'Unknown Album Title',
        releasedYear: new Date(release_date).getFullYear() || undefined,
        source: 'DEEZER',
        sourceId: id.toString()
      };
    }
    throw new Error(`Failed to fetch track meta data from Deezer.`);
  }
  logger.warn(`Failed to fetch song metadata from Deezer`, {
    status: res.status,
    statusText: res.statusText
  });
  return undefined;
}

export const searchSongMetadataResultsInInternet = async (
  songTitle: string,
  songArtsits = [] as string[]
) => {
  // resultsController.abort();
  const providers = [
    fetchSongMetadataResultsFromITunes(songTitle, songArtsits ? songArtsits.join(' ') : undefined),
    searchSongMetadataResultsInDeezer(songTitle, songArtsits ? songArtsits.join(' ') : undefined),
    fetchSongMetadataResultsFromLastFM(songTitle, songArtsits ? songArtsits.join(' ') : undefined)
  ];

  const results = await Promise.allSettled(providers);
  const failures = results.filter((result) => result.status === 'rejected');

  failures.forEach((failure) => {
    if (failure.status === 'rejected')
      logger.warn('Failed to fetch song metadata hits from a provider.', {
        error: failure.reason
      });
  });

  if (failures.length === providers.length) throw new MetadataProvidersUnavailableError();

  return results.flatMap((result) => (result.status === 'fulfilled' ? result.value : []));
};

export const fetchSongMetadataFromInternet = async (
  source: SongMetadataSource,
  sourceId: string
): Promise<SongMetadataResultFromInternet | undefined> => {
  // metadataController.abort();
  if (source === 'LAST_FM' && lastFMHitCache.id === sourceId) return lastFMHitCache.data;

  if (source === 'ITUNES') {
    const metadata = fetchSongMetadataFromItunes(sourceId);
    if (metadata) return metadata;

    logger.debug(`Failed to fetch song metadata from itunes api hit cache.`);
    return undefined;
  }

  if (source === 'DEEZER') {
    const metadata = await fetchSongMetadataFromDeezer(sourceId).catch((error) =>
      logger.debug(`Failed to fetch song metadata from Deezer API.`, { error })
    );

    if (metadata) return metadata;
    return undefined;
  }

  return undefined;
};
