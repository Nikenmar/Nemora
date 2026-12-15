/*
 * The playback parts of the view's `App.tsx` (3.0.5), copied unchanged and in its order into one
 * component; the rest of App is not here. Only the lines before the first part and after the last
 * are the oracle's.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { usePlaybackController, type PlaybackReasons } from './app/usePlaybackController';
import { usePlayerListeners } from './app/usePlayerListeners';
import { useQueueOperations } from './app/useQueueOperations';
import { playbackRecovery, player } from './app/bootstrap';
import ListeningDataSession, { type EndReason, type StartReason } from './other/listeningDataSession';
import { createPlaybackIntent } from './other/playbackIntent';
import { freshMediaUrl, nextRecoveryAction } from './other/playbackRecovery';
import { rememberedPosition, rememberPosition } from './other/resumePosition';
import { loadShuffleData } from './other/smartShuffle';
import toggleSongIsFavorite from './other/toggleSongIsFavorite';
import { dispatch, store } from './store';
import log from './utils/log';
import storage from './utils/localStorage';

const nothing = () => undefined;

export const App = (
  addNewNotifications: (notices: { id: string; content: string }[]) => void,
  changePromptMenuData: (isVisible?: boolean, prompt?: unknown) => void
) => {
  const t = ((key: string, values?: { title?: string }) => values?.title ?? key) as never;
  const changeCurrentActivePage = nothing;
  const manageWindowBlurOrFocus = nothing;
  const manageWindowFullscreen = nothing;
  const setDynamicThemesFromSongPalette = nothing;
  const isImageBasedDynamicThemesEnabled = false;

  const refStartPlay = useRef(false);
  const [playbackIntent] = useState(createPlaybackIntent);
  const recoveryTimerRef = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => {
    const clearRecoveryTimer = () => {
      if (recoveryTimerRef.current !== undefined) {
        clearTimeout(recoveryTimerRef.current);
        recoveryTimerRef.current = undefined;
      }
    };
    const unsubscribe = playbackIntent.onInvalidate(clearRecoveryTimer);
    return () => {
      unsubscribe();
      clearRecoveryTimer();
    };
  }, [playbackIntent]);

  // Where the song is, for the next start: every few seconds while it plays, at once on a pause, a
  // seek or the window closing (the app can quit without a pause or a quit event).
  useEffect(() => {
    const remember = (now: boolean) => () =>
      rememberPosition(store.state.currentSongData.songId, player.currentTime, now);
    const often = remember(false);
    const atOnce = remember(true);
    player.addEventListener('timeupdate', often);
    player.addEventListener('pause', atOnce);
    player.addEventListener('seeked', atOnce);
    window.addEventListener('pagehide', atOnce);
    window.addEventListener('beforeunload', atOnce);
    return () => {
      player.removeEventListener('timeupdate', often);
      player.removeEventListener('pause', atOnce);
      player.removeEventListener('seeked', atOnce);
      window.removeEventListener('pagehide', atOnce);
      window.removeEventListener('beforeunload', atOnce);
    };
  }, []);

  const handleBeforeQuitEvent = useCallback(async () => {
    rememberPosition(store.state.currentSongData.songId, player.currentTime, true);
    storage.playback.setCurrentSongOptions('stoppedPosition', player.currentTime);
    storage.playback.setPlaybackOptions('isRepeating', store.state.player.isRepeating);
    storage.playback.setPlaybackOptions('isShuffling', store.state.player.isShuffling);
    storage.playback.setPlaybackOptions('isTierShuffling', store.state.player.isTierShuffling);
  }, []);

  // app/usePlayerListeners.ts
  usePlayerListeners({ handleBeforeQuitEvent, manageWindowBlurOrFocus, manageWindowFullscreen, refStartPlay, later: () => ({ addSongTitleToTitleBar, handleSkipForwardClick, managePlaybackErrors, songFinished: () => recordRef.current?.stopRecording('finished'), toggleSongPlayback }) });

  useEffect(() => {
    // LOCAL STORAGE
    const { playback, preferences, queue } = storage.getAllItems();

    const syncLocalStorage = () => {
      const allItems = storage.getAllItems();
      dispatch({ type: 'UPDATE_LOCAL_STORAGE', data: allItems });

      console.log('local storage updated');
    };

    document.addEventListener('localStorage', syncLocalStorage);

    // if (playback?.volume) {
    //   dispatch({ type: 'UPDATE_VOLUME', data: playback.volume });
    // }

    if (
      store.state.navigationHistory.history.at(-1)?.pageTitle !== preferences?.defaultPageOnStartUp
    )
      changeCurrentActivePage(preferences?.defaultPageOnStartUp);

    toggleShuffling(playback?.isShuffling);
    toggleRepeat(playback?.isRepeating);

    // Restore Smart Shuffle: only set the flag and warm the weight cache. The
    // saved queue is already in its smart order, so we do NOT reshuffle here —
    // that's what made the earlier attempt behave backwards after a restart.
    if (playback?.isTierShuffling) {
      dispatch({ type: 'TOGGLE_TIER_SHUFFLE_STATE', data: true });
      loadShuffleData().catch((err) => console.error(err));
    }

    const startupToken = playbackIntent.current();
    let cancelResumeListener: (() => void) | undefined;
    window.api.audioLibraryControls
      .checkForStartUpSongs()
      .then((startUpSongData) => {
        if (!playbackIntent.isCurrent(startupToken)) return undefined;
        if (startUpSongData) playSongFromUnknownSource(startUpSongData, true);
        else if (playback?.currentSong.songId) {
          setStartReason('resume');
          const songId = playback.currentSong.songId;
          // Where it stopped: the small resume key, else what the last quit saved.
          const resumeAt = rememberedPosition(songId) ?? (Number(playback.currentSong.stoppedPosition) || 0);
          // The position can only be set once the engine has the track: `playSong` loads it
          // asynchronously, and a seek before that is dropped (the old code lost it every time).
          const loadPromise = Promise.resolve(playSong(songId, false));
          const resumeToken = playbackIntent.current();
          loadPromise
            .then(() => {
              if (!playbackIntent.isCurrent(resumeToken) || !(resumeAt > 1)) return;
              const seek = () => {
                cleanup();
                if (!playbackIntent.isCurrent(resumeToken)) return;
                const length = player.duration;
                // A song that was over starts again from the top.
                if (Number.isFinite(length) && resumeAt > length - 3) return;
                player.currentTime = resumeAt;
                dispatch({ type: 'UPDATE_SONG_POSITION', data: resumeAt });
                document.dispatchEvent(new CustomEvent('player/positionChange', { detail: resumeAt }));
              };
              const unsubInvalidate = playbackIntent.onInvalidate(() => cleanup());
              const cleanup = () => {
                player.removeEventListener('loadedmetadata', seek);
                unsubInvalidate();
                cancelResumeListener = undefined;
              };
              cancelResumeListener = cleanup;
              if (player.readyState >= 1) seek();
              else player.addEventListener('loadedmetadata', seek, { once: true });
            })
            .catch((err) => console.error(err));
        }
        return undefined;
      })
      .catch((err) => console.error(err));

    if (queue) {
      const updatedQueue = {
        ...store.state.localStorage.queue,
        queue: queue.queue || [],
        queueType: queue.queueType,
        queueId: queue.queueId
      };

      // dispatch({ type: 'UPDATE_QUEUE', data: updatedQueue });
      storage.queue.setQueue(updatedQueue);
    } else {
      window.api.audioLibraryControls
        .getAllSongs()
        .then((audioData) => {
          if (!audioData) return undefined;
          createQueue(
            audioData.data.map((song) => song.songId),
            'songs'
          );
          return undefined;
        })
        .catch((err) => console.error(err));
    }

    return () => {
      cancelResumeListener?.();
      document.removeEventListener('localStorage', syncLocalStorage);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const managePlaybackErrors = useCallback(
    (appError: unknown) => {
      const intentToken = playbackIntent.current();
      const playerErrorData = player.error;
      console.error(appError, playerErrorData);

      const { songId, path: songPath, title } = store.state.currentSongData;
      const key = songId || songPath || 'unknown-source';
      const attempt = playbackRecovery.record(key);
      const action = nextRecoveryAction(playbackRecovery.state(key), playerErrorData?.code);
      const positionBeforeRecovery = player.currentTime;

      const reload = () => {
        if (!playbackIntent.isCurrent(intentToken)) return;
        if (!player.src) return;
        // A fresh stamp, not a bare load(): the webview can answer load() from
        // its cache with the very response that just failed, which makes every
        // retry look like proof that the file is broken.
        player.src = freshMediaUrl(player.src);
        player.load();
        player.currentTime = positionBeforeRecovery;
      };

      const scheduleReload = (delayMs: number) => {
        if (!playbackIntent.isCurrent(intentToken)) return;
        if (recoveryTimerRef.current !== undefined) clearTimeout(recoveryTimerRef.current);
        recoveryTimerRef.current = setTimeout(() => {
          recoveryTimerRef.current = undefined;
          reload();
        }, delayMs);
      };

      const giveUp = (reason: string) => {
        if (!playbackIntent.isCurrent(intentToken)) return;
        log(
          'The player could not open a track and every recovery step was spent.',
          { appError, playerErrorData, songPath, attempt, reason },
          'ERROR'
        );
        player.pause();
        addNewNotifications([
          {
            id: 'playbackFailed',
            content: t('notifications.songCouldNotBePlayed', { title: title || songPath || '' }),
            iconName: 'error',
            iconClassName: 'ms-icon'
          }
        ]);
      };

      if (action.step === 'report') {
        giveUp(playerErrorData ? `MediaError code ${playerErrorData.code}` : 'no MediaError');
        return undefined;
      }

      if (action.step === 'retry') {
        log('Retrying a track the player refused.', {
          songPath,
          attempt,
          delayMs: action.delayMs,
          code: playerErrorData?.code
        });
        scheduleReload(action.delayMs);
        return undefined;
      }

      playbackRecovery.markRepairAttempted(key);
      void window.api.songUpdates
        .healSongForPlayback(songId || songPath)
        .then((repaired) => {
          if (!playbackIntent.isCurrent(intentToken)) return undefined;
          if (repaired) {
            log('Repaired a track the player refused to open; retrying it.', { songPath });
            reload();
            return undefined;
          }
          // Nothing in the file needed repairing, so the cause is elsewhere -
          // and "elsewhere" very often means the file is not finished arriving.
          // Hand the failure back to the ladder rather than ending here; it has
          // a longer wait left and a bounded number of them.
          log('Nothing to repair in a track the player refused; waiting instead.', { songPath });
          scheduleReload(1000);
          return undefined;
        })
        .catch((error: unknown) => {
          if (!playbackIntent.isCurrent(intentToken)) return;
          // A repair that cannot even read the file is itself evidence: that is
          // what a half-copied track looks like from here. Same treatment - let
          // the ladder spend its remaining wait before anyone is told anything.
          log('Could not repair a track the player refused to open.', { error, songPath }, 'ERROR');
          scheduleReload(1000);
        });
      return undefined;
    },
    [addNewNotifications, playbackIntent, t]
  );

  const toggleSongPlayback = useCallback(
    (startPlay?: boolean) => {
      if (store.state.currentSongData?.songId) {
        if (typeof startPlay !== 'boolean' || startPlay === player.paused) {
          if (player.readyState > 0) {
            if (player.paused) {
              player
                .play()
                .then(() => {
                  const playbackChange = new CustomEvent('player/playbackChange');
                  return player.dispatchEvent(playbackChange);
                })
                .catch((err) => managePlaybackErrors(err));
              return player.play();
            }
            if (player.ended) {
              player.currentTime = 0;
              player
                .play()
                .then(() => {
                  const playbackChange = new CustomEvent('player/playbackChange');
                  return player.dispatchEvent(playbackChange);
                })
                .catch((err) => managePlaybackErrors(err));
              return player.play();
            }
            const playbackChange = new CustomEvent('player/playbackChange');
            player.dispatchEvent(playbackChange);
            return player.pause();
          }
        }
      } else
        addNewNotifications([
          {
            id: 'noSongToPlay',
            content: t('notifications.selectASongToPlay'),
            iconName: 'error',
            iconClassName: 'ms-icon'
          }
        ]);
      return undefined;
    },
    [addNewNotifications, t, managePlaybackErrors]
  );

  const addSongTitleToTitleBar = useCallback(() => {
    if (store.state.currentSongData.title && store.state.currentSongData.artists)
      document.title = `${store.state.currentSongData.title} - ${
        Array.isArray(store.state.currentSongData.artists) &&
        store.state.currentSongData.artists.map((artist) => artist.name).join(', ')
      }`;
  }, []);

  const toggleRepeat = useCallback((newState?: RepeatTypes) => {
    const repeatState =
      newState ||
      (store.state.player.isRepeating === 'false'
        ? 'repeat'
        : store.state.player.isRepeating === 'repeat'
          ? 'repeat-1'
          : 'false');

    dispatch({
      type: 'UPDATE_IS_REPEATING_STATE',
      data: repeatState
    });
  }, []);

  const recordRef = useRef<ListeningDataSession>(undefined);
  /** Why the current song is about to stop, set by whatever moves the queue. */
  const endReasonRef = useRef<EndReason>('user_selected');
  /** Why the next song starts: the queue moving on, previous, the restored session; otherwise the
   * user picked it. Read once by the next session, and only for a few seconds: a skip that plays
   * nothing (the end of the queue) must not label the user's next own pick. */
  const startReasonRef = useRef<{ reason: StartReason; at: number }>({ reason: 'user_selected', at: 0 });
  const setStartReason = (reason: StartReason) => {
    startReasonRef.current = { reason, at: performance.now() };
  };

  const consumePlaybackReasons = useCallback((): PlaybackReasons => {
    const endReason = endReasonRef.current;
    endReasonRef.current = 'user_selected';
    const pending = startReasonRef.current;
    const startReason = performance.now() - pending.at < 10_000 ? pending.reason : 'user_selected';
    startReasonRef.current = { reason: 'user_selected', at: 0 };
    return { startReason, endReason };
  }, []);

  const recordListeningData = useCallback(
    (
      songId: string,
      duration: number,
      isRepeating = false,
      isKnownSource = true,
      reasons?: PlaybackReasons
    ) => {
      if (recordRef?.current?.songId !== songId || isRepeating) {
        const endReason = reasons?.endReason ?? endReasonRef.current;
        if (!reasons?.endReason) endReasonRef.current = 'user_selected';
        recordRef.current?.stopRecording(endReason);

        let startReason: StartReason;
        if (reasons?.startReason) {
          startReason = reasons.startReason;
        } else {
          const pending = startReasonRef.current;
          startReason = performance.now() - pending.at < 10_000 ? pending.reason : 'user_selected';
          startReasonRef.current = { reason: 'user_selected', at: 0 };
        }

        const listeningDataSession = new ListeningDataSession(
          player,
          songId,
          duration,
          isKnownSource,
          startReason
        );
        listeningDataSession.recordListeningData();
        recordRef.current = listeningDataSession;
      }
    },
    []
  );

  // app/usePlaybackController.tsx
  const { playSong, playSongFromUnknownSource, fetchSongFromUnknownSource, changeQueueCurrentSongIndex, handleSkipBackwardClick, handleSkipForwardClick } = usePlaybackController({ t, changePromptMenuData, consumePlaybackReasons, endReasonRef, isImageBasedDynamicThemesEnabled, playbackIntent, recordListeningData, refStartPlay, setDynamicThemesFromSongPalette, setStartReason, toggleSongPlayback });

  // app/useQueueOperations.ts
  const { toggleShuffling, createQueue, toggleTierShuffle, updateQueueData } = useQueueOperations({ t, addNewNotifications, changeQueueCurrentSongIndex, playSong, setStartReason });

  const toggleIsFavorite = useCallback(
    (isFavorite?: boolean, onlyChangeCurrentSongData = false) => {
      toggleSongIsFavorite(
        store.state.currentSongData.songId,
        store.state.currentSongData.isAFavorite,
        isFavorite,
        onlyChangeCurrentSongData
      )
        .then((newFavorite) => {
          if (typeof newFavorite === 'boolean') {
            store.state.currentSongData.isAFavorite = newFavorite;
            return dispatch({
              type: 'TOGGLE_IS_FAVORITE_STATE',
              data: newFavorite
            });
          }
          return undefined;
        })
        .catch((err) => console.error(err));
    },
    []
  );

  const updateVolume = useCallback((volume: number) => {
    storage.playback.setVolumeOptions('value', volume);

    dispatch({
      type: 'UPDATE_VOLUME_VALUE',
      data: volume
    });
  }, []);

  const updateSongPosition = useCallback((position: number) => {
    if (position >= 0 && position <= player.duration) player.currentTime = position;
  }, []);

  const toggleMutedState = useCallback((isMute?: boolean) => {
    if (isMute !== undefined) {
      if (isMute !== store.state.player.volume.isMuted) {
        dispatch({ type: 'UPDATE_MUTED_STATE', data: isMute });
      }
    } else {
      dispatch({ type: 'UPDATE_MUTED_STATE' });
    }
  }, []);

  const updateCurrentSongData = useCallback(
    (callback: (prevData: AudioPlayerData) => AudioPlayerData) => {
      const prevData = store.state.currentSongData;
      const updatedData = callback(prevData);
      if (!updatedData || updatedData === prevData) return;
      if (prevData.songId && updatedData.songId && updatedData.songId !== prevData.songId) return;
      dispatch({ type: 'CURRENT_SONG_DATA_CHANGE', data: updatedData });
    },
    []
  );

  const clearAudioPlayerData = useCallback(() => {
    playbackIntent.invalidate();
    toggleSongPlayback(false);

    player.currentTime = 0;
    player.pause();

    const updatedQueue = store.state.localStorage.queue.queue.filter(
      (songId) => songId !== store.state.currentSongData.songId
    );
    updateQueueData(null, updatedQueue);

    dispatch({ type: 'CURRENT_SONG_DATA_CHANGE', data: {} as AudioPlayerData });

    addNewNotifications([
      {
        id: 'songPausedOnDelete',
        duration: 7500,
        content: t('notifications.playbackPausedDueToSongDeletion')
      }
    ]);
  }, [addNewNotifications, playbackIntent, t, toggleSongPlayback, updateQueueData]);

  const updateEqualizerOptions = useCallback((options: Equalizer) => {
    storage.equalizerPreset.setEqualizerPreset(options);
  }, []);

  return {
    playSong, playSongFromUnknownSource, fetchSongFromUnknownSource, changeQueueCurrentSongIndex, handleSkipBackwardClick,
    handleSkipForwardClick, createQueue, toggleTierShuffle, updateQueueData, toggleSongPlayback, toggleRepeat, updateVolume,
    updateSongPosition, toggleMutedState, updateCurrentSongData, clearAudioPlayerData, updateEqualizerOptions,
    toggleIsFavorite
  };
};
