import { default as stringSimilarity, ReturnTypeEnums } from 'didyoumean2';

import type { DeezerArtistInfo, DeezerArtistInfoApi } from '../../../types/deezer_api';
import type { SimilarArtist } from '../../../types/last_fm_artist_info_api';
import getArtistInfoFromLastFM from './lastFm/getArtistInfoFromLastFM';
import { isConnectedToInternet as checkInternetConnection } from './isOnline';
import { logger } from './logger';
import type { NetworkRepository } from './repository';

const DEEZER_BASE_URL = 'https://api.deezer.com/';

const getArtistInfoFromDeezer = async (artistName: string): Promise<DeezerArtistInfo[]> => {
  const isConnectedToInternet = checkInternetConnection();
  if (isConnectedToInternet) {
    try {
      const url = new URL('/search/artist', DEEZER_BASE_URL);
      // NATIVE: 3.0.5 encoded the name once more, which searchParams does already. (Deezer understood both.)
      url.searchParams.set('q', artistName.trim());

      const res = await fetch(url);
      if (res.ok) {
        const data = (await res.json()) as DeezerArtistInfoApi;
        if (data.total > 0) return data.data;

        logger.info('No matching artists results on Deezer', { artistName });
        return [];
      }
      logger.warn('Failed to fetch artist info from Deezer', {
        status: res.status,
        statusText: res.statusText
      });
      return [];
    } catch (error) {
      logger.error(`Failed to parse json data fetched from deezer api about artists artworks.`, {
        error
      });
      return [];
    }
  } else {
    logger.warn(
      `Failed to fetch from deezer api about artists artworks. App is not connected to the internet.`,
      { isConnectedToInternet }
    );
    return [];
  }
};

const validDeezerArtistImageUrlRegex = /\/artist\/\w+\//;

const getAValidDeezerArtistImage = (imageUrl: string) => {
  const isValid = validDeezerArtistImageUrlRegex.test(imageUrl);
  validDeezerArtistImageUrlRegex.lastIndex = 0;

  if (isValid) return imageUrl;
  return undefined;
};

const getArtistArtworksFromNet = async (artist: SavableArtist) => {
  if (artist.onlineArtworkPaths) return artist.onlineArtworkPaths;
  const isConnectedToInternet = checkInternetConnection();

  if (isConnectedToInternet) {
    const info = await getArtistInfoFromDeezer(artist.name);
    if (info.length > 0) {
      const closestResult = stringSimilarity(
        artist.name,
        info as unknown as Record<string, unknown>[],
        {
          caseSensitive: false,
          matchPath: ['name'],
          returnType: ReturnTypeEnums.FIRST_CLOSEST_MATCH
        }
      ) as unknown as DeezerArtistInfo | null;

      if (closestResult) {
        const picture_xl = getAValidDeezerArtistImage(closestResult?.picture_xl);
        // NATIVE: 3.0.5 chose the size first, so Deezer's empty picture in one size hid the others.
        const { picture_small: small, picture_medium: medium, picture_big: big, picture_xl: xl } = closestResult;
        const picture_small = [small, medium, big, xl].find(getAValidDeezerArtistImage);
        const picture_medium = [medium, big, xl, small].find(getAValidDeezerArtistImage);

        if (picture_small && picture_medium)
          return {
            picture_small,
            picture_medium,
            picture_xl
          };
        logger.debug(`Artist artwork for ${artist.artistId} from deezer is a placeholder image.`, {
          images: [
            closestResult?.picture_small,
            closestResult?.picture_medium,
            closestResult?.picture_big,
            closestResult?.picture_xl
          ]
        });
      }
    }
  }
  return undefined;
};

const getArtistDataFromSavableArtistData = (repository: NetworkRepository, artist: SavableArtist): Artist => {
  const artworkPaths = repository.getArtistArtworkPath(artist.artworkName);
  return { ...artist, artworkPaths };
};

type ArtistInfoPayload = Awaited<ReturnType<typeof getArtistInfoFromLastFM>>;

const getSimilarArtistsFromArtistInfo = (
  repository: NetworkRepository,
  data: ArtistInfoPayload,
  artists: SavableArtist[]
) => {
  const unparsedsimilarArtistData = data.artist?.similar?.artist;
  const availableArtists: SimilarArtist[] = [];
  const unAvailableArtists: SimilarArtist[] = [];

  if (Array.isArray(unparsedsimilarArtistData)) {
    similarArtistLoop: for (const unparsedSimilarArtist of unparsedsimilarArtistData) {
      for (const artist of artists) {
        if (artist.name === unparsedSimilarArtist.name) {
          availableArtists.push({
            name: artist.name,
            url: unparsedSimilarArtist.url,
            artistData: getArtistDataFromSavableArtistData(repository, artist)
          });
          continue similarArtistLoop;
        }
      }
      unAvailableArtists.push({
        name: unparsedSimilarArtist.name,
        url: unparsedSimilarArtist.url
      });
    }
  }

  return { availableArtists, unAvailableArtists };
};

const getArtistInfoFromNet = async (repository: NetworkRepository, artistId: string): Promise<ArtistInfoFromNet> => {
  logger.debug(
    `Requested artist information related to an artist with id ${artistId} from the internet`
  );
  const artists = repository.getArtists();
  if (Array.isArray(artists) && artists.length > 0) {
    for (let x = 0; x < artists.length; x += 1) {
      if (artists[x].artistId === artistId) {
        const artist = artists[x];
        const [artistArtworks, artistInfo] = await Promise.all([
          getArtistArtworksFromNet(artist),
          getArtistInfoFromLastFM(artist.name)
        ]);

        if (artistArtworks && artistInfo) {
          const artistPalette = await repository.generatePalette(artistArtworks.picture_medium);
          const similarArtists = getSimilarArtistsFromArtistInfo(repository, artistInfo, artists);

          if (!artist.onlineArtworkPaths) {
            artists[x].onlineArtworkPaths = artistArtworks;
            repository.setArtists(artists);
            repository.emitDataUpdate('artists/artworks');
          }
          return {
            artistArtworks,
            artistBio: artistInfo.artist.bio.summary,
            artistPalette,
            similarArtists,
            tags: artistInfo.artist?.tags?.tag || []
          };
        }

        const errMessage = `Failed to fetch artist info or artworks from deezer network from last-fm network.`;
        logger.error(errMessage, { artistId, artistInfo, artistArtworks });
        throw new Error(errMessage);
      }
    }
    logger.debug(
      `No artists found with the given name ${artistId} when trying to fetch artist info from the internet.`
    );
    throw new Error(`no artists found with the given name ${artistId}`);
  }
  logger.debug(
    `ERROR OCCURRED WHEN SEARCHING FOR ARTISTS IN getArtistInfoFromNet FUNCTION. ARTISTS ARRAY IS EMPTY.`
  );
  throw new Error('NO_ARTISTS_FOUND' as MessageCodes);
};

export default getArtistInfoFromNet;
