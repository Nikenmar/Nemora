import { useContext, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useStore } from '@tanstack/react-store';

import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import { store } from '../../store';
import Button from '../Button';
import Img from '../Img';
import EqualizerBars from '../ui/EqualizerBars';
import Icon from '../ui/Icon';

import DefaultSongCover from '../../assets/images/webp/song_cover_default.webp';

type Props = {
  /** What was played last, for when nothing is loaded in the player yet. */
  lastPlayed?: SongData | AudioInfo;
};

const ContinueHero = ({ lastPlayed }: Props) => {
  const { t } = useTranslation();
  const { toggleSongPlayback, playSong, changeCurrentActivePage, updatePlayerType } =
    useContext(AppUpdateContext);
  const currentSongData = useStore(store, (state) => state.currentSongData);
  const playing = useStore(store, (state) => state.player.isCurrentSongPlaying);
  const queue = useStore(store, (state) => state.localStorage.queue);
  const [upNext, setUpNext] = useState<SongData[]>([]);

  const hasCurrent = !!currentSongData?.songId;
  const isPlaying = hasCurrent && playing;
  const title = (hasCurrent ? currentSongData.title : lastPlayed?.title) || t('common.unknownTitle');
  const artists = hasCurrent ? currentSongData.artists : lastPlayed?.artists;
  const artwork = hasCurrent
    ? currentSongData.artworkPath
    : lastPlayed?.artworkPaths?.artworkPath;

  useEffect(() => {
    if (queue.currentSongIndex === null || queue.queue.length === 0) return setUpNext([]);
    const ids = queue.queue.slice(queue.currentSongIndex + 1, queue.currentSongIndex + 4);
    if (ids.length === 0) return setUpNext([]);
    const controller = new AbortController();
    window.api.audioLibraryControls
      .getSongInfo(ids)
      .then((songs) => {
        if (controller.signal.aborted || !songs) return;
        setUpNext(ids.map((id) => songs.find((song) => song.songId === id)).filter(Boolean) as SongData[]);
      })
      .catch(() => {
        if (!controller.signal.aborted) setUpNext([]);
      });
    return () => controller.abort();
  }, [queue.currentSongIndex, queue.queue]);

  if (!hasCurrent && !lastPlayed) return null;

  const remaining =
    queue.currentSongIndex === null ? 0 : Math.max(0, queue.queue.length - queue.currentSongIndex - 1);

  const resume = () => {
    if (hasCurrent) toggleSongPlayback();
    else if (lastPlayed) playSong(lastPlayed.songId);
  };
  const coverAction = hasCurrent ? t('player.openInFullScreen') : t('homePage.resume');
  const label = isPlaying ? t('song.playingNow') : t('homePage.continue');
  const artist = artists?.map((a) => a.name).join(', ') || t('common.unknownArtist');

  return (
    <section
      className="continue-hero relative grid min-w-0 grid-cols-[auto_minmax(0,1fr)] items-center overflow-hidden rounded-panel bg-surface-1"
      aria-label={label}
    >
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0 bg-[radial-gradient(28rem_14rem_at_10%_50%,color-mix(in_srgb,var(--cover-glow)_var(--cover-glow-strength),transparent),transparent_75%)]"
      />
      <button
        type="button"
        className="home-cover group relative aspect-square overflow-hidden rounded-cover-lg shadow-[0_14px_34px_rgb(0_0_0/0.35)]"
        aria-label={coverAction}
        data-tooltip={coverAction}
        onClick={() => hasCurrent ? updatePlayerType('full') : resume()}
      >
        <Img src={artwork} fallbackSrc={DefaultSongCover} alt="" className="h-full w-full object-cover" />
        <span className="absolute bottom-2 right-2 rounded-full bg-shade/60 p-2 text-on-media opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
          <Icon name={hasCurrent ? 'open_in_full' : 'play_arrow'} size={20} />
        </span>
      </button>
      <div className="relative min-w-0">
        <p className="flex items-center gap-2 text-small text-ink-dim">
          {isPlaying && <EqualizerBars isPlaying />}
          {label}
        </p>
        <h2 className="mt-1 line-clamp-3 text-hero font-semibold text-ink [overflow-wrap:anywhere]" title={title}>
          {title}
        </h2>
        <p className="mt-1 truncate text-section text-ink-dim" title={artist}>{artist}</p>
        <div className="mt-5 flex flex-wrap items-center gap-2">
          <Button
            label={isPlaying ? t('player.pause') : t('homePage.resume')}
            iconName={isPlaying ? 'pause' : 'play_arrow'}
            variant="primary"
            size="lg"
            className="!mr-0"
            clickHandler={resume}
          />
          {hasCurrent && (
            <Button
              tooltipLabel={t('player.lyrics')}
              iconName="lyrics"
              variant="secondary"
              size="lg"
              className="!mr-0"
              clickHandler={() => changeCurrentActivePage('Lyrics')}
            />
          )}
          {remaining > 0 && (
            <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label={t('homePage.upNext')}>
              <Button
                label={t('homePage.queueWithCount', { count: remaining })}
                iconName="queue_music"
                className="home-queue !mr-0"
                clickHandler={() => changeCurrentActivePage('CurrentQueue')}
              />
              {upNext.map((song, index) => {
                const name = song.title || t('common.unknownTitle');
                const by = song.artists?.map((a) => a.name).join(', ') || t('common.unknownArtist');
                return (
                  <button
                    type="button"
                    key={`${index}-${song.songId}`}
                    className="group relative h-8 w-8 overflow-hidden rounded-cover-sm"
                    aria-label={`${t('player.play')} ${name}, ${by}`}
                    data-tooltip={`${name} · ${by}`}
                    onClick={() => playSong(song.songId)}
                  >
                    <Img
                      src={song.artworkPaths?.optimizedArtworkPath}
                      fallbackSrc={DefaultSongCover}
                      alt=""
                      className="h-full w-full object-cover"
                    />
                    <span className="absolute inset-0 grid place-items-center bg-shade/50 text-on-media opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100">
                      <Icon name="play_arrow" filled size={17} />
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </section>
  );
};

export default ContinueHero;
