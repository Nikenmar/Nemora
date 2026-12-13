import { useContext, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useStore } from '@tanstack/react-store';

import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import { loadSmartLists, smartListsStore, type SmartListId } from '../../other/forYou';
import { useDefaultPlaylistOrder, usePlaylist, usePlaylistSongs } from '../../hooks/usePlaylist';
import Button from '../Button';
import SecondaryContainer from '../SecondaryContainer';
import SongCard from '../SongsPage/SongCard';

import DefaultSongCover from '../../assets/images/webp/song_cover_default.webp';

type Props = { noOfVisibleSongs: number };

/** Rediscover follows the system playlist. Other tabs keep the ranking of their smart list. */
const ForYouShelf = ({ noOfVisibleSongs }: Props) => {
  const { t } = useTranslation();
  const { changeCurrentActivePage } = useContext(AppUpdateContext);
  const lists = useStore(smartListsStore, (s) => s);
  const rediscover = usePlaylist('Rediscover')?.songs;
  const playlistOrder = useDefaultPlaylistOrder();
  const [active, setActive] = useState<SmartListId>('rediscover');

  useEffect(() => {
    loadSmartLists().catch((error) => console.error(error));
  }, []);

  const tabs = useMemo(() => {
    const out: { id: SmartListId; ids: string[] }[] = [];
    if (rediscover?.length) out.push({ id: 'rediscover', ids: rediscover });
    for (const list of lists ?? []) {
      if (list.id !== 'rediscover') out.push({ id: list.id, ids: list.entries.map((e) => e.songId) });
    }
    return out;
  }, [lists, rediscover]);

  const current = tabs.find((tab) => tab.id === active) ?? tabs[0];
  const songs = usePlaylistSongs(
    current?.ids,
    current?.id === 'rediscover' ? playlistOrder : 'addedOrder',
    'notSelected',
    noOfVisibleSongs
  );

  if (!current) return null;

  return (
    <SecondaryContainer className="for-you-container appear-from-bottom flex h-fit flex-col pb-8">
      <div className="title-container mb-3 flex items-center justify-between gap-4 pr-4">
        <div className="flex min-w-0 items-center gap-4">
          <h2 className="shrink-0 text-title font-semibold text-ink">{t('forYou.title')}</h2>
          <div role="tablist" aria-label={t('forYou.title')} className="flex min-w-0 gap-1 overflow-x-auto">
            {tabs.map((tab) => (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={tab.id === current.id}
                className={`h-7 shrink-0 rounded-full px-3 text-small outline-none transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-echo ${
                  tab.id === current.id ? 'bg-accent text-on-accent' : 'bg-surface-2 text-ink-dim hover:text-ink'
                }`}
                onClick={() => setActive(tab.id)}
              >
                {t(`forYou.list.${tab.id}`)}
              </button>
            ))}
          </div>
        </div>
        <Button
          label={t('common.showAll')}
          variant="ghost"
          size="sm"
          className="show-all-btn !mr-0 shrink-0"
          clickHandler={() =>
            current.id === 'rediscover'
              ? changeCurrentActivePage('PlaylistInfo', { playlistId: 'Rediscover' })
              : changeCurrentActivePage('SmartList', { list: current.id })
          }
        />
      </div>
      <div
        role="tabpanel"
        style={{ gridTemplateColumns: `repeat(${noOfVisibleSongs},minmax(0,1fr))` }}
        className="songs-container grid gap-x-5 pr-4"
      >
        {songs.map((song, index) => (
          <SongCard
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
            version={'version' in song ? (song.version ?? null) : null}
          />
        ))}
      </div>
    </SecondaryContainer>
  );
};

export default ForYouShelf;
