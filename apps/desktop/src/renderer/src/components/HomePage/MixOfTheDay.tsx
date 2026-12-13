import { useContext, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { TFunction } from 'i18next';
import { useStore } from '@tanstack/react-store';

import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import { loadMix, mixStore, mixSummary } from '../../other/forYou';
import { parseDataUpdateBatch } from '../../other/dataUpdateBatches';
import Button from '../Button';
import Img from '../Img';

import DefaultSongCover from '../../assets/images/webp/song_cover_default.webp';

export const formatLength = (seconds: number, t: TFunction): string => {
  const minutes = Math.round(seconds / 60);
  return minutes >= 60
    ? t('forYou.lengthHours', { hours: Math.floor(minutes / 60), minutes: minutes % 60 })
    : t('forYou.lengthMinutes', { minutes });
};

interface CachedMixMeta {
  key: string;
  covers: ArtworkPaths[];
  seconds: number;
}

let cachedMixMeta: CachedMixMeta | null = null;

export const resetMixMetaCacheForTest = () => {
  cachedMixMeta = null;
};

/**
 * Today's second card (PLAN/19 D2): the mix of the day, made once a day from Smart Shuffle's
 * favourites, forgotten favourites, songs never heard and an island of the taste map. Play starts
 * it; the card opens it as a page; New mix makes another.
 */
const MixOfTheDay = () => {
  const { t } = useTranslation();
  const { createQueue, changeCurrentActivePage } = useContext(AppUpdateContext);
  const mix = useStore(mixStore, (s) => s);
  const ids = useMemo(() => (mix ? mix.songs.map((s) => s.songId) : []), [mix]);
  const mixIdsKey = useMemo(() => ids.join('|'), [ids]);
  const [metaVersion, setMetaVersion] = useState(0);
  const [covers, setCovers] = useState<ArtworkPaths[]>(() =>
    cachedMixMeta && cachedMixMeta.key === mixIdsKey ? cachedMixMeta.covers : []
  );
  const [seconds, setSeconds] = useState<number>(() =>
    cachedMixMeta && cachedMixMeta.key === mixIdsKey ? cachedMixMeta.seconds : 0
  );
  const [isMaking, setIsMaking] = useState(false);

  useEffect(() => {
    loadMix().catch((error) => console.error(error));
  }, []);

  useEffect(() => {
    const onUpdates = (e: Event) => {
      if (!('detail' in e)) return;
      const batch = parseDataUpdateBatch((e as DetailAvailableEvent<DataUpdateEvent[]>).detail);
      if (batch.songsStructural) {
        cachedMixMeta = null;
        setMetaVersion((v) => v + 1);
      }
    };
    document.addEventListener('app/dataUpdates', onUpdates);
    return () => document.removeEventListener('app/dataUpdates', onUpdates);
  }, []);

  useEffect(() => {
    if (!mixIdsKey || ids.length === 0) {
      setCovers([]);
      setSeconds(0);
      return undefined;
    }
    if (cachedMixMeta && cachedMixMeta.key === mixIdsKey) {
      setCovers(cachedMixMeta.covers);
      setSeconds(cachedMixMeta.seconds);
      return undefined;
    }
    let isLive = true;
    window.api.audioLibraryControls
      .getSongInfo(ids)
      .then((songs) => {
        if (!isLive || !Array.isArray(songs)) return;
        const seen = new Set<string>();
        const art: ArtworkPaths[] = [];
        for (const song of songs) {
          const artwork = song.artworkPaths;
          // Prefer high-res 512px artworkPath, fall back to 128px optimizedArtworkPath.
          const path = artwork?.artworkPath || artwork?.optimizedArtworkPath;
          if (!path || artwork.isDefaultArtwork || seen.has(path)) continue;
          seen.add(path);
          art.push(artwork);
          if (art.length === 4) break;
        }
        // Compute total duration across the entire mix even after 4 distinct covers are found.
        const totalSeconds = songs.reduce((sum, s) => sum + (s.duration || 0), 0);
        cachedMixMeta = { key: mixIdsKey, covers: art, seconds: totalSeconds };
        setCovers(art);
        setSeconds(totalSeconds);
      })
      .catch(() => undefined);
    return () => {
      isLive = false;
    };
  }, [ids, mixIdsKey, metaVersion]);

  if (!mix || mix.songs.length === 0) return null;

  const open = () => changeCurrentActivePage('SmartList', { list: 'mix' });

  return (
    <section className="mix-of-the-day" aria-label={t('forYou.mixTitle')}>
      <div className="mix-sleeves" aria-hidden>
        {covers.length === 0 && <Img src={DefaultSongCover} alt="" />}
        {covers.map(({ artworkPath, optimizedArtworkPath }) => (
          <Img
            key={artworkPath || optimizedArtworkPath}
            src={artworkPath || optimizedArtworkPath}
            fallbackSrc={optimizedArtworkPath || DefaultSongCover}
            alt=""
          />
        ))}
      </div>
      <div className="mix-copy">
        <p className="text-small font-medium text-ink-dim">{t('forYou.madeToday')}</p>
        <h2>
          <button type="button" className="mix-open" onClick={open}>
            {t('forYou.mixTitle')}
          </button>
        </h2>
        <p className="mix-summary line-clamp-2 text-body text-ink-dim">{mixSummary(mix, t)}</p>
        <p className="mix-duration mt-2 text-small font-medium text-ink">
          {t('forYou.songCount', { count: ids.length })}
          {seconds > 0 && <span className="ml-3">{formatLength(seconds, t)}</span>}
        </p>
        <div className="mix-actions sleeve-actions flex items-center gap-2">
          <Button
            label={t('forYou.play')}
            iconName="play_arrow"
            variant="primary"
            size="lg"
            className="mix-play !mr-0"
            clickHandler={() => createQueue(ids, 'songs', false, undefined, true)}
          />
          <Button
            tooltipLabel={t('forYou.newMix')}
            iconName="autorenew"
            variant="ghost"
            size="lg"
            className="!mr-0"
            iconClassName={isMaking ? 'animate-spin-ease' : ''}
            isDisabled={isMaking}
            clickHandler={() => {
              setIsMaking(true);
              loadMix(true)
                .catch((error) => console.error(error))
                .finally(() => setIsMaking(false));
            }}
          />
        </div>
      </div>
    </section>
  );
};

export default MixOfTheDay;
