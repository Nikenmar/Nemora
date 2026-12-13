import { useContext } from 'react';
import { useTranslation } from 'react-i18next';
import { useStore } from '@tanstack/react-store';

import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import { store } from '../../store';
import Button from '../Button';
import Img from '../Img';
import EqualizerBars from '../ui/EqualizerBars';
import Icon from '../ui/Icon';
import '../ui/albumSleeve.css';

type Props = { lastPlayed?: SongData | AudioInfo };

const ContinueHero = ({ lastPlayed }: Props) => {
  const { t } = useTranslation();
  const { toggleSongPlayback, playSong, updatePlayerType, changeCurrentActivePage } =
    useContext(AppUpdateContext);
  const current = useStore(store, (state) => state.currentSongData);
  const playing = useStore(store, (state) => state.player.isCurrentSongPlaying);
  const light = useStore(store, (state) => !state.localStorage.preferences.isCoverLightDisabled);
  const loaded = !!current.songId;
  const song = loaded ? current : lastPlayed;
  if (!song) return null;

  const title = song.title || t('common.unknownTitle');
  const artists = song.artists?.map((artist) => artist.name).join(', ') || t('common.unknownArtist');
  const artwork = loaded ? current.artworkPath : lastPlayed?.artworkPaths?.artworkPath;
  const isPlaying = loaded && playing;
  const resume = () => {
    if (loaded) toggleSongPlayback();
    else if (lastPlayed) playSong(lastPlayed.songId);
  };
  const coverAction = loaded ? t('player.openInFullScreen') : t('homePage.resume');
  const label = isPlaying ? t('song.playingNow') : t('homePage.continue');

  return (
    <section className="continue-hero" aria-label={label}>
      {light && artwork && (
        <div className="sleeve-reflection" aria-hidden>
          <Img src={artwork} alt="" />
        </div>
      )}
      <button
        type="button"
        aria-label={coverAction}
        data-tooltip={coverAction}
        className="home-cover album-sleeve"
        onClick={() => (loaded ? updatePlayerType('full') : resume())}
      >
        <span className="compact-disc" aria-hidden />
        <span className="album-jacket">
          <Img src={artwork} alt="" className="h-full w-full object-cover" />
          <Icon name={loaded ? 'open_in_full' : 'play_arrow'} size={21} />
        </span>
      </button>
      <div className="relative min-w-0">
        <p className="flex items-center gap-2 text-body font-medium text-ink-dim">
          {isPlaying ? <EqualizerBars isPlaying /> : <Icon name="history" size={17} />}
          {label}
        </p>
        <h2 className="sleeve-title" title={title}>
          {title}
        </h2>
        <p className="mt-1.5 truncate text-section text-ink-dim" title={artists}>
          {artists}
        </p>
        <div className="sleeve-actions flex items-center gap-2">
          <Button
            label={isPlaying ? t('player.pause') : t('homePage.resume')}
            iconName={isPlaying ? 'pause' : 'play_arrow'}
            variant="primary"
            size="lg"
            className="!mr-0 !bg-ink !text-canvas hover:!opacity-90"
            clickHandler={resume}
          />
          {loaded && (
            <Button
              tooltipLabel={t('player.lyrics')}
              iconName="lyrics"
              size="lg"
              className="!mr-0 !bg-ink/10 !text-ink hover:!bg-ink/20"
              clickHandler={() => changeCurrentActivePage('Lyrics')}
            />
          )}
        </div>
      </div>
    </section>
  );
};

export default ContinueHero;
