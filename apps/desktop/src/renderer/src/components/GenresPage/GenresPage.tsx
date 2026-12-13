import { isSelectAll } from '@renderer/utils/shortcutKey';
import { useContext, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import useSelectAllHandler from '../../hooks/useSelectAllHandler';
import storage from '../../utils/localStorage';
import i18n from '../../i18n';

import Dropdown, { type DropdownOption } from '../Dropdown';
import MainContainer from '../MainContainer';
import Genre from './Genre';
import Button from '../Button';

import VirtualizedGrid from '../VirtualizedGrid';
import { store } from '@renderer/store';
import {
  createCoalescedLoader,
  parseDataUpdateBatch,
  shouldRefreshGenresPage
} from '../../other/dataUpdateBatches';
import { useStore } from '@tanstack/react-store';
import EmptyState from '../ui/EmptyState';

const genreSortTypes: DropdownOption<GenreSortTypes>[] = [
  { label: i18n.t('sortTypes.aToZ'), value: 'aToZ' },
  { label: i18n.t('sortTypes.zToA'), value: 'zToA' },
  {
    label: i18n.t('sortTypes.noOfSongsDescending'),
    value: 'noOfSongsDescending'
  },
  {
    label: i18n.t('sortTypes.noOfSongsAscending'),
    value: 'noOfSongsAscending'
  }
];
const MIN_ITEM_WIDTH = 320;
const MIN_ITEM_HEIGHT = 180;

const GenresPage = () => {
  const isMultipleSelectionEnabled = useStore(
    store,
    (state) => state.multipleSelectionsData.isEnabled
  );
  const multipleSelectionsData = useStore(store, (state) => state.multipleSelectionsData);
  const currentlyActivePage = useStore(store, (state) => state.currentlyActivePage);
  const sortingStates = useStore(store, (state) => state.localStorage.sortingStates);

  const { updateCurrentlyActivePageData, toggleMultipleSelections } = useContext(AppUpdateContext);
  const { t } = useTranslation();

  const [genresData, setGenresData] = useState([] as Genre[] | null);
  const [sortingOrder, setSortingOrder] = useState<GenreSortTypes>(
    (currentlyActivePage?.data?.sortingOrder as GenreSortTypes) ||
      sortingStates?.genresPage ||
      'aToZ'
  );

  useEffect(() => {
    const loader = createCoalescedLoader(async (isCurrent) => {
      const genres = await window.api.genresData.getGenresData([], sortingOrder);
      if (isCurrent() && Array.isArray(genres)) {
        setGenresData(genres.length > 0 ? genres : null);
      }
    });
    loader.restart();

    const manageGenreDataUpdatesInGenresPage = (e: Event) => {
      if ('detail' in e) {
        const dataEvents = (e as DetailAvailableEvent<DataUpdateEvent[]>).detail;
        if (shouldRefreshGenresPage(parseDataUpdateBatch(dataEvents))) {
          loader.trigger();
        }
      }
    };
    document.addEventListener('app/dataUpdates', manageGenreDataUpdatesInGenresPage);
    return () => {
      loader.dispose();
      document.removeEventListener('app/dataUpdates', manageGenreDataUpdatesInGenresPage);
    };
  }, [sortingOrder]);

  useEffect(
    () => storage.sortingStates.setSortingStates('genresPage', sortingOrder),
    [sortingOrder]
  );

  const selectAllHandler = useSelectAllHandler(genresData as Genre[], 'genre', 'genreId');

  return (
    <MainContainer
      className="genres-list-container appear-from-bottom !h-full overflow-hidden !pb-0 text-ink"
      focusable
      onKeyDown={(e) => {
        if (isSelectAll(e)) {
          e.stopPropagation();
          selectAllHandler();
        }
      }}
    >
      <>
        {genresData && genresData.length > 0 && (
          <div className="title-container mb-5 mt-1 flex flex-col gap-3 pr-4 text-ink">
            <div className="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1">
              <h1 className="text-page font-semibold text-ink">{t('common.genre_other')}</h1>
              <div className="other-stats-container flex items-center text-small text-ink-dim">
                {isMultipleSelectionEnabled &&
                multipleSelectionsData.multipleSelections.length > 0 ? (
                  <div className="text-small font-medium text-echo">
                    {t('common.selectionWithCount', {
                      count: multipleSelectionsData.multipleSelections.length
                    })}
                  </div>
                ) : (
                  genresData &&
                  genresData.length > 0 && (
                    <div className="no-of-genres">
                      {t('common.genreWithCount', { count: genresData.length })}
                    </div>
                  )
                )}
              </div>
            </div>
            <div className="other-controls-container flex flex-wrap items-center gap-2">
              <Button
                label={t(`common.${isMultipleSelectionEnabled ? 'unselectAll' : 'select'}`)}
                className="select-btn !mr-0"
                iconName={isMultipleSelectionEnabled ? 'remove_done' : 'checklist'}
                clickHandler={() => toggleMultipleSelections(!isMultipleSelectionEnabled, 'genre')}
              />
              <Dropdown
                name="genreSortDropdown"
                value={sortingOrder}
                options={genreSortTypes}
                onChange={(e) => {
                  updateCurrentlyActivePageData((currentData) => ({
                    ...currentData,
                    sortingOrder: e.currentTarget.value as ArtistSortTypes
                  }));
                  setSortingOrder(e.currentTarget.value as GenreSortTypes);
                }}
              />
            </div>
          </div>
        )}
        <div
          className={`genres-container flex h-full flex-wrap ${!(genresData && genresData.length > 0) && 'hidden'}`}
        >
          {genresData && genresData.length > 0 && (
            <VirtualizedGrid
              data={genresData}
              fixedItemWidth={MIN_ITEM_WIDTH}
              fixedItemHeight={MIN_ITEM_HEIGHT}
              // scrollTopOffset={currentlyActivePage.data?.scrollTopOffset}
              itemContent={(index, genre) => {
                return (
                  <Genre
                    index={index}
                    title={genre.name}
                    songIds={genre.songs.map((song) => song.songId)}
                    selectAllHandler={selectAllHandler}
                    {...genre}
                  />
                );
              }}
            />
          )}
        </div>
        {genresData === null && (
          <EmptyState className="no-songs-container h-full" iconName="category" title={t('genresPage.empty')} />
        )}
      </>
    </MainContainer>
  );
};

export default GenresPage;
