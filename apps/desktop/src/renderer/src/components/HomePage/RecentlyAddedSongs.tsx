import { isSelectAll } from '@renderer/utils/shortcutKey';
import { useContext, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import useSelectAllHandler from '../../hooks/useSelectAllHandler';
import SongCard from '../SongsPage/SongCard';
import DefaultSongCover from '../../assets/images/webp/song_cover_default.webp';
import SecondaryContainer from '../SecondaryContainer';
import Button from '../Button';

type Props = { latestSongs: AudioInfo[]; columns: number };

const RecentlyAddedSongs = ({ latestSongs, columns }: Props) => {
  const { changeCurrentActivePage } = useContext(AppUpdateContext);
  const { t } = useTranslation();

  // Keep three rows as the window resizes. Select All should only include visible songs.
  const visible = useMemo(() => latestSongs.slice(0, columns * 3), [latestSongs, columns]);
  const selectAllHandler = useSelectAllHandler(visible, 'songs', 'songId');

  if (!visible.length) return null;

  return (
    <SecondaryContainer
      className="recently-added-songs-container appear-from-bottom h-fit w-full pb-8"
      focusable
      onKeyDown={(e) => {
        if (isSelectAll(e)) {
          e.stopPropagation();
          selectAllHandler();
        }
      }}
    >
      <div className="title-container mb-3 flex items-center justify-between pr-4 text-title font-semibold text-ink">
        {t('homePage.recentlyAddedSongs')}
        <Button
          label={t('common.showAll')}
          tooltipLabel={t('homePage.openSongsWithNewestSortOption')}
          variant="ghost"
          size="sm"
          className="show-all-btn !mr-0"
          clickHandler={() =>
            changeCurrentActivePage('Songs', {
              sortingOrder: 'dateAddedAscending'
            })
          }
        />
      </div>
      <div
        style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
        className="songs-container grid gap-x-7 gap-y-1 pr-4"
      >
        {visible.map((song, index) => (
          <SongCard
            compactDuration={song.duration ?? 0}
            index={index}
            key={song.songId}
            title={song.title}
            artworkPath={song.artworkPaths?.artworkPath || DefaultSongCover}
            path={song.path}
            songId={song.songId}
            artists={song.artists}
            album={song.album}
            palette={song.paletteData}
            isAFavorite={song.isAFavorite}
            isBlacklisted={song.isBlacklisted}
            selectAllHandler={selectAllHandler}
          />
        ))}
      </div>
    </SecondaryContainer>
  );
};

export default RecentlyAddedSongs;
