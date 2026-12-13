import { useCallback, useContext, useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";
import Button from "../../Button";
import SecondaryContainer from "../../SecondaryContainer";
import Song from "../../SongsPage/Song";
import { playableSongIdsFromKeys } from "../../SongsPage/songSelection";
import { AppUpdateContext } from "../../../contexts/AppUpdateContext";
import { useStore } from "@tanstack/react-store";
import { store } from "@renderer/store";

type Props = {
  songs: SongData[];
  totalCount?: number;
  activeFilter?: SearchFilters;
  searchInput: string;
  noOfVisibleSongs?: number;
};

const SongSearchResultsContainer = (props: Props) => {
  const {
    searchInput,
    songs,
    totalCount = songs.length,
    activeFilter = "All",
    noOfVisibleSongs = 5,
  } = props;
  const multipleSelectionsData = useStore(
    store,
    (state) => state.multipleSelectionsData,
  );
  const isMultipleSelectionEnabled = useStore(
    store,
    (state) => state.multipleSelectionsData.isEnabled,
  );
  const preferences = useStore(
    store,
    (state) => state.localStorage.preferences,
  );

  const {
    toggleMultipleSelections,
    changeCurrentActivePage,
    createQueue,
    playSong,
    playbackIntent,
  } = useContext(AppUpdateContext);
  const { t } = useTranslation();

  const mountedRef = useRef(true);
  const playSeqRef = useRef(0);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const handleSongPlayBtnClick = useCallback(
    (currSongId: string) => {
      if (
        totalCount <= songs.length ||
        typeof window.api.search.getSearchSongKeys !== "function"
      ) {
        const queueSongIds = songs
          .filter((song) => !song.isBlacklisted)
          .map((song) => song.songId);
        createQueue(queueSongIds, "songs", false, undefined, false);
        playSong(currSongId, true);
        return;
      }

      // Reserve S1 intent before fetching the full compact search key order.
      const intentToken = playbackIntent?.begin();
      const seq = ++playSeqRef.current;
      void window.api.search
        .getSearchSongKeys(activeFilter, searchInput)
        .then((keys) => {
          if (
            !mountedRef.current ||
            playSeqRef.current !== seq ||
            (playbackIntent &&
              intentToken !== undefined &&
              !playbackIntent.isCurrent(intentToken))
          ) {
            return;
          }
          const queueSongIds = playableSongIdsFromKeys(keys);
          if (!queueSongIds.includes(currSongId)) return;
          createQueue(queueSongIds, "songs", false, undefined, false);
          playSong(currSongId, true);
        })
        .catch((err) => console.error(err));
    },
    [
      activeFilter,
      createQueue,
      playSong,
      playbackIntent,
      searchInput,
      songs,
      totalCount,
    ],
  );

  const songResults = useMemo(
    () =>
      songs.length > 0
        ? songs
            .map((song, index) => {
              if (index < noOfVisibleSongs)
                return (
                  <Song
                    key={song.songId}
                    index={index}
                    isIndexingSongs={preferences?.isSongIndexingEnabled}
                    title={song.title}
                    artists={song.artists}
                    album={song.album}
                    artworkPaths={song.artworkPaths}
                    duration={song.duration}
                    songId={song.songId}
                    path={song.path}
                    isAFavorite={song.isAFavorite}
                    year={song.year}
                    isBlacklisted={song.isBlacklisted}
                    version={"version" in song ? (song.version ?? null) : null}
                    onPlayClick={handleSongPlayBtnClick}
                  />
                );
              return undefined;
            })
            .filter((song) => song !== undefined)
        : [],
    [
      handleSongPlayBtnClick,
      preferences?.isSongIndexingEnabled,
      noOfVisibleSongs,
      songs,
    ],
  );

  return (
    <SecondaryContainer
      className={`secondary-container songs-list-container ${
        songResults.length > 0 ? "active relative mt-8" : "absolute mt-4"
      }`}
    >
      <>
        <div
          className={`title-container mb-8 mt-1 flex items-center pr-4 text-title font-semibold text-ink ${
            songResults.length > 0
              ? "visible opacity-100"
              : "invisible opacity-0"
          }`}
        >
          <div className="container flex">
            Songs{" "}
            <div className="other-stats-container ml-12 flex items-center text-xs">
              {totalCount > 0 && (
                <span className="no-of-songs">
                  {t(
                    `searchPage.${
                      totalCount > noOfVisibleSongs
                        ? "resultAndVisibleCount"
                        : "resultCount"
                    }`,
                    { count: totalCount, noVisible: noOfVisibleSongs },
                  )}
                </span>
              )}
            </div>
          </div>
          <div className="other-controls-container flex">
            <Button
              label={t(
                `common.${
                  isMultipleSelectionEnabled &&
                  multipleSelectionsData.selectionType === "songs"
                    ? "unselectAll"
                    : "select"
                }`,
              )}
              className="select-btn text-sm md:text-lg md:[&>.button-label-text]:hidden md:[&>.icon]:mr-0"
              iconName={
                isMultipleSelectionEnabled &&
                multipleSelectionsData.selectionType === "songs"
                  ? "remove_done"
                  : "checklist"
              }
              clickHandler={() =>
                toggleMultipleSelections(!isMultipleSelectionEnabled, "songs")
              }
              isDisabled={
                isMultipleSelectionEnabled &&
                multipleSelectionsData.selectionType !== "songs"
              }
              tooltipLabel={t(
                `common.${isMultipleSelectionEnabled ? "unselectAll" : "select"}`,
              )}
            />
            {totalCount > noOfVisibleSongs && (
              <Button
                label={t("common.showAll")}
                iconName="apps"
                className="show-all-btn text-sm font-normal"
                clickHandler={() =>
                  changeCurrentActivePage("AllSearchResults", {
                    searchQuery: searchInput,
                    searchFilter: "Songs" as SearchFilters,
                  })
                }
              />
            )}
          </div>
        </div>
        <div
          className={`songs-container mb-12 ${
            songResults.length > 0
              ? "visible translate-y-0 opacity-100"
              : "invisible translate-y-8 opacity-0 transition-transform"
          }`}
        >
          {songResults}
        </div>
      </>
    </SecondaryContainer>
  );
};

export default SongSearchResultsContainer;
