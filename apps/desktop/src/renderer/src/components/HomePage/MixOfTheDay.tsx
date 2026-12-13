import { useContext, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { TFunction } from 'i18next';
import { useStore } from '@tanstack/react-store';

import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import { loadMix, mixStore, mixSummary } from '../../other/forYou';
import Button from '../Button';
import Img from '../Img';

import DefaultSongCover from '../../assets/images/webp/song_cover_default.webp';

export const formatLength = (seconds: number, t: TFunction): string => {
  const minutes = Math.round(seconds / 60);
  return minutes >= 60
    ? t('forYou.lengthHours', { hours: Math.floor(minutes / 60), minutes: minutes % 60 })
    : t('forYou.lengthMinutes', { minutes });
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
  const [covers, setCovers] = useState<ArtworkPaths[]>([]);
  const [seconds, setSeconds] = useState(0);
  const [isMaking, setIsMaking] = useState(false);

  useEffect(() => {
    loadMix().catch((error) => console.error(error));
  }, []);

  useEffect(() => {
    if (!mix || mix.songs.length === 0) return undefined;
    let isLive = true;
    window.api.audioLibraryControls
      .getSongInfo(mix.songs.map((s) => s.songId))
      .then((songs) => {
        if (!isLive || !songs) return;
        const seen = new Set<string>();
        const art: ArtworkPaths[] = [];
        for (const song of songs) {
          const artwork = song.artworkPaths;
          const path = artwork?.artworkPath || artwork?.optimizedArtworkPath;
          if (!path || artwork.isDefaultArtwork || seen.has(path)) continue;
          seen.add(path);
          art.push(artwork);
          if (art.length === 4) break;
        }
        setCovers(art);
        setSeconds(songs.reduce((sum, s) => sum + (s.duration || 0), 0));
      })
      .catch(() => undefined);
    return () => {
      isLive = false;
    };
  }, [mix]);

  if (!mix || mix.songs.length === 0) return null;

  const ids = mix.songs.map((s) => s.songId);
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
