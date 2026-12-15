// PLAN/21 P21.5: moved from App.tsx as it was. The playback controller - playing a song (from the
// library or an unknown file), moving through the queue, skipping back and forward; App calls the
// hook where these were, so the hooks keep their order.
import { type ReactNode, useCallback, useEffect, useState } from 'react';
import type { TFunction } from 'i18next';

import ErrorPrompt from '../components/ErrorPrompt';
import { dispatch, store } from '../store';
import log from '../utils/log';
import storage from '../utils/localStorage';
import { ownVersionOf } from '../other/songSound';
import { setPlayingVersion } from '../other/soundEffects';
import updateQueueOnSongPlay from '../other/updateQueueOnSongPlay';
import type { EndReason, StartReason } from '../other/listeningDataSession';
import { createPlaybackIntent, type PlaybackIntent } from '../other/playbackIntent';
import { playbackRecovery, player } from './bootstrap';
import { SongUnplayableErrorPrompt } from './lazyScreens';

export type PlaybackReasons = {
  startReason?: StartReason;
  endReason?: EndReason;
};

export type UsePlaybackControllerDeps = {
  t: TFunction;
  changePromptMenuData: (isVisible?: boolean, prompt?: ReactNode | null, className?: string) => void;
  endReasonRef: { current: EndReason };
  isImageBasedDynamicThemesEnabled: boolean;
  recordListeningData: (
    songId: string,
    duration: number,
    isRepeating?: boolean,
    isKnownSource?: boolean,
    reasons?: PlaybackReasons
  ) => void;
  consumePlaybackReasons?: () => PlaybackReasons;
  playbackIntent?: PlaybackIntent;
  refStartPlay: { current: boolean };
  setDynamicThemesFromSongPalette: (artworkPath?: string) => void;
  setStartReason: (reason: StartReason) => void;
  toggleSongPlayback: (startPlay?: boolean) => void;
};

export const usePlaybackController = ({
  t,
  changePromptMenuData,
  endReasonRef,
  isImageBasedDynamicThemesEnabled,
  recordListeningData,
  consumePlaybackReasons,
  playbackIntent: sharedIntent,
  refStartPlay,
  setDynamicThemesFromSongPalette,
  setStartReason,
  toggleSongPlayback
}: UsePlaybackControllerDeps) => {
  const [fallbackIntent] = useState(createPlaybackIntent);
  const intent = sharedIntent ?? fallbackIntent;

  useEffect(
    () => () => {
      intent.invalidate();
    },
    [intent]
  );

  const loadKnownSong = useCallback(
    (
      songId: string,
      isStartPlay: boolean,
      playAsCurrentSongIndex: boolean,
      targetQueueIndex: number | undefined,
      token: number
    ) => {
      if (!intent.isCurrent(token)) return Promise.resolve(undefined);
      if (store.state.currentSongData.songId === songId) {
        toggleSongPlayback();
        return Promise.resolve(undefined);
      }

      const reasons = consumePlaybackReasons?.();
      const startedAt = performance.now();

      return window.api.audioLibraryControls
        .getSong(songId)
        .then((songData) => {
          if (!intent.isCurrent(token)) return undefined;
          console.debug('timeForSongFetch', `${(performance.now() - startedAt).toFixed(2)}ms`);
          if (songData) {
            console.log('playSong', songId, songData.path);

            dispatch({ type: 'CURRENT_SONG_DATA_CHANGE', data: songData });
            // A version (PLAN/18 D6) plays with its own sound, a switched song with the sound it
            // was given; any other row with the panel's.
            setPlayingVersion(songData.version ?? ownVersionOf(songData.songId) ?? null);

            storage.playback.setCurrentSongOptions('songId', songData.songId);

            player.src = `${songData.path}?ts=${Date.now()}`;
            // Everything that follows the position (bar, lyrics) starts the new song at 0 now,
            // not at the next report.
            document.dispatchEvent(new CustomEvent('player/positionChange', { detail: 0 }));

            const trackChangeEvent = new CustomEvent('player/trackchange', {
              detail: songId
            });
            player.dispatchEvent(trackChangeEvent);

            refStartPlay.current = isStartPlay;

            if (isStartPlay) toggleSongPlayback();

            if (isImageBasedDynamicThemesEnabled)
              setDynamicThemesFromSongPalette(songData.artworkPath);

            if (reasons) recordListeningData(songId, songData.duration, false, true, reasons);
            else recordListeningData(songId, songData.duration);

            storage.queue.setQueue(
              updateQueueOnSongPlay(
                store.state.localStorage.queue,
                songData.songId,
                playAsCurrentSongIndex,
                targetQueueIndex
              )
            );
          } else console.log(songData);
          return undefined;
        })
        .catch((err) => {
          if (!intent.isCurrent(token)) return undefined;
          console.error(err);
          changePromptMenuData(true, <SongUnplayableErrorPrompt err={err} />);
          return undefined;
        });
    },
    // App's refs and setStartReason (which only writes a ref) are stable; the list is App's, as it was.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [
      changePromptMenuData,
      consumePlaybackReasons,
      intent,
      isImageBasedDynamicThemesEnabled,
      recordListeningData,
      setDynamicThemesFromSongPalette,
      toggleSongPlayback
    ]
  );

  const playSong = useCallback(
    (
      songId: string,
      isStartPlay = true,
      playAsCurrentSongIndex = false,
      targetQueueIndex?: number
    ) => {
      const token = intent.begin();
      playbackRecovery.reset();
      if (typeof songId === 'string') {
        return loadKnownSong(songId, isStartPlay, playAsCurrentSongIndex, targetQueueIndex, token);
      }
      changePromptMenuData(
        true,
        <ErrorPrompt
          reason="SONG_ID_UNDEFINED"
          message={`${t('player.errorTitle')}\nERROR : SONG_ID_UNDEFINED`}
        />
      );
      return log(
        'ERROR OCCURRED WHEN TRYING TO PLAY A S0NG.',
        {
          error: 'Song id is of unknown type',
          songIdType: typeof songId,
          songId
        },
        'ERROR'
      );
    },
    [changePromptMenuData, intent, loadKnownSong, t]
  );

  const applyUnknownSource = useCallback(
    (audioPlayerData: AudioPlayerData, isStartPlay: boolean, token: number) => {
      if (!audioPlayerData || !intent.isCurrent(token)) return;
      const { isKnownSource } = audioPlayerData;
      if (isKnownSource) {
        void loadKnownSong(audioPlayerData.songId, isStartPlay, false, undefined, token);
      } else {
        const reasons = consumePlaybackReasons?.();
        playbackRecovery.reset();
        console.log('playSong', audioPlayerData.path);
        dispatch({
          type: 'CURRENT_SONG_DATA_CHANGE',
          data: audioPlayerData
        });
        // NATIVE: 3.0.5 played the file with the sound of the version heard before it.
        setPlayingVersion(null);
        player.src = `${audioPlayerData.path}?ts=${Date.now()}`;
        refStartPlay.current = isStartPlay;
        if (isStartPlay) toggleSongPlayback();

        if (reasons)
          recordListeningData(audioPlayerData.songId, audioPlayerData.duration, undefined, false, reasons);
        else recordListeningData(audioPlayerData.songId, audioPlayerData.duration, undefined, false);
      }
    },
    // App's refs are stable; the list matches App's dependencies.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [consumePlaybackReasons, intent, loadKnownSong, recordListeningData, toggleSongPlayback]
  );

  const playSongFromUnknownSource = useCallback(
    (audioPlayerData: AudioPlayerData, isStartPlay = true) => {
      if (!audioPlayerData) return;
      const token = intent.begin();
      applyUnknownSource(audioPlayerData, isStartPlay, token);
    },
    [applyUnknownSource, intent]
  );

  const fetchSongFromUnknownSource = useCallback(
    (songPath: string) => {
      const token = intent.begin();
      playbackRecovery.reset();
      window.api.unknownSource
        .getSongFromUnknownSource(songPath)
        .then((res) => {
          if (!intent.isCurrent(token)) return undefined;
          applyUnknownSource(res, true, token);
          return undefined;
        })
        .catch((err) => {
          if (!intent.isCurrent(token)) return undefined;
          console.error(err);
          changePromptMenuData(true, <SongUnplayableErrorPrompt err={err} />);
          return undefined;
        });
    },
    [applyUnknownSource, changePromptMenuData, intent]
  );

  const changeQueueCurrentSongIndex = useCallback(
    (currentSongIndex: number, isPlaySong = true) => {
      console.log('currentSongIndex', currentSongIndex);
      // dispatch({ type: 'UPDATE_QUEUE_CURRENT_SONG_INDEX', data: currentSongIndex });

      storage.queue.setCurrentSongIndex(currentSongIndex);

      if (isPlaySong)
        playSong(
          store.state.localStorage.queue.queue[currentSongIndex],
          true,
          false,
          currentSongIndex
        );
    },
    [playSong]
  );

  // NATIVE: in 3.0.5 a move that lands on the song in the player (the only one of the queue, the same
  // one twice in a row) played or paused it, and what was heard from then on was not recorded.
  const moveTo = useCallback(
    (index: number) => {
      const { songId, duration } = store.state.currentSongData;
      if (!songId || store.state.localStorage.queue.queue[index] !== songId) {
        changeQueueCurrentSongIndex(index);
        return;
      }
      storage.queue.setCurrentSongIndex(index);
      intent.begin();
      playbackRecovery.reset();
      player.currentTime = 0;
      toggleSongPlayback(true);
      recordListeningData(songId, duration, true);
    },
    [changeQueueCurrentSongIndex, intent, recordListeningData, toggleSongPlayback]
  );

  const handleSkipBackwardClick = useCallback(() => {
    const queue = store.state.localStorage.queue;
    const { currentSongIndex } = queue;
    if (player.currentTime > 5) {
      player.currentTime = 0;
      return;
    }
    endReasonRef.current = 'user_previous';
    setStartReason('user_previous');
    if (typeof currentSongIndex === 'number') {
      if (currentSongIndex === 0) {
        if (queue.queue.length > 0) moveTo(queue.queue.length - 1);
      } else moveTo(currentSongIndex - 1);
    } else moveTo(0);
    // App's refs and setStartReason (which only writes a ref) are stable; the list is App's, as it was.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [changeQueueCurrentSongIndex]);

  const handleSkipForwardClick = useCallback(
    (reason: SongSkipReason = 'USER_SKIP') => {
      const queue = store.state.localStorage.queue;

      const { currentSongIndex } = queue;
      // A song that played to its end has already closed its session as finished.
      if (reason === 'USER_SKIP') endReasonRef.current = 'user_next';
      // Next, or the end of a song: the queue brings the next one, the user did not pick it.
      setStartReason('auto');
      if (store.state.player.isRepeating === 'repeat-1' && reason !== 'USER_SKIP') {
        player.currentTime = 0;
        toggleSongPlayback(true);
        recordListeningData(
          store.state.currentSongData.songId,
          store.state.currentSongData.duration,
          true
        );
      } else if (typeof currentSongIndex === 'number') {
        if (queue.queue.length > 0) {
          if (queue.queue.length - 1 === currentSongIndex) {
            if (store.state.player.isRepeating === 'repeat') moveTo(0);
          } else moveTo(currentSongIndex + 1);
        } else console.log('Queue is empty.');
      } else if (queue.queue.length > 0) moveTo(0);
    },
    // App's refs and setStartReason (which only writes a ref) are stable; the list is App's, as it was.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [changeQueueCurrentSongIndex, recordListeningData, toggleSongPlayback]
  );

  return {
    playSong,
    playSongFromUnknownSource,
    fetchSongFromUnknownSource,
    changeQueueCurrentSongIndex,
    handleSkipBackwardClick,
    handleSkipForwardClick
  };
};
