import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { valueRounder } from '../../../utils/valueRounder';
import { createCoalescedLoader, parseDataUpdateBatch } from '../../../other/dataUpdateBatches';

const STAT_KEYS: readonly (keyof LibraryCounts)[] = [
  'songs',
  'artists',
  'albums',
  'playlists',
  'genres'
];

const AppStats = () => {
  const { t } = useTranslation();

  // Keep null until a verified response arrives so errors/loading never render five false zeroes.
  const [stats, setStats] = useState<LibraryCounts | null>(null);
  const [hasError, setHasError] = useState(false);

  useEffect(() => {
    const loader = createCoalescedLoader(async (isCurrent) => {
      try {
        const res = await window.api.audioLibraryControls.getLibraryCounts();
        if (!isCurrent()) return;
        if (
          res &&
          typeof res.songs === 'number' &&
          typeof res.artists === 'number' &&
          typeof res.albums === 'number' &&
          typeof res.genres === 'number' &&
          typeof res.playlists === 'number'
        ) {
          setStats(res);
          setHasError(false);
        }
      } catch (err) {
        if (!isCurrent()) return;
        console.error(err);
        setHasError(true);
      }
    });

    const onUpdates = (e: Event) => {
      if (!('detail' in e)) return;
      const batch = parseDataUpdateBatch((e as DetailAvailableEvent<DataUpdateEvent[]>).detail);
      if (
        batch.songsStructural ||
        batch.artists ||
        batch.albums ||
        batch.genres ||
        batch.playlistsCatalog ||
        batch.playlistsGeneral ||
        batch.musicFolders
      ) {
        loader.trigger();
      }
    };

    loader.restart();
    document.addEventListener('app/dataUpdates', onUpdates);
    return () => {
      loader.dispose();
      document.removeEventListener('app/dataUpdates', onUpdates);
    };
  }, []);

  const statComponents = useMemo(
    () =>
      STAT_KEYS.map((statKey) => {
        const value = stats ? stats[statKey] : null;
        const countForLabel = value ?? 0;
        let keyName;

        switch (statKey) {
          case 'songs':
            keyName = t(`common.song`, { count: countForLabel });
            break;
          case 'artists':
            keyName = t(`common.artist`, { count: countForLabel });
            break;
          case 'albums':
            keyName = t(`common.album`, { count: countForLabel });
            break;
          case 'playlists':
            keyName = t(`common.playlist`, { count: countForLabel });
            break;
          case 'genres':
            keyName = t(`common.genre`, { count: countForLabel });
            break;

          default:
            break;
        }

        return (
          <span
            className="flex flex-col items-center border-[3px] border-b-0 border-r-0 border-t-0 border-surface-2 py-4 text-lg first:border-l-0"
            title={value !== null ? `${value} ${statKey}` : undefined}
            key={statKey}
          >
            <span className="text-section font-semibold text-ink">
              {value !== null ? valueRounder(value) : '—'}
            </span>
            <span className="lowercase opacity-75">{keyName}</span>
          </span>
        );
      }),
    [stats, t]
  );

  return (
    <div
      className="mx-auto my-8 grid max-w-4xl grid-cols-5 rounded-lg border-[3px] border-surface-2"
      aria-busy={stats === null && !hasError}
      data-stats-status={stats !== null ? 'ready' : hasError ? 'error' : 'loading'}
    >
      {statComponents}
    </div>
  );
};

export default AppStats;
