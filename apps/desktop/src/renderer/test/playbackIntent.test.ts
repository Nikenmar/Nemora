import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async () => () => undefined)
}));

import { usePlaybackController } from '../src/app/usePlaybackController';
import { player } from '../src/app/bootstrap';
import { dispatch, store } from '../src/store';
import storage from '../src/utils/localStorage';
import updateQueueOnSongPlay from '../src/other/updateQueueOnSongPlay';
import * as soundEffects from '../src/other/soundEffects';

type Deferred<T> = ReturnType<typeof Promise.withResolvers<T>>;

const makeSong = (songId: string, overrides: Partial<AudioPlayerData> = {}): AudioPlayerData => ({
  songId,
  title: `Title ${songId}`,
  artists: [{ artistId: `artist-${songId}`, name: `Artist ${songId}` }],
  album: { albumId: `album-${songId}`, name: `Album ${songId}` },
  duration: 180,
  artworkPath: `http://nemora.localhost/covers/${songId}.webp`,
  path: `http://nemora.localhost/music/${songId}.flac`,
  isAFavorite: false,
  isKnownSource: true,
  isBlacklisted: false,
  ...overrides
});

describe('S1: playback intent guards', () => {
  let host: HTMLDivElement;
  let root: Root;
  let controller: ReturnType<typeof usePlaybackController>;
  let changePromptMenuData: ReturnType<typeof vi.fn>;
  let recordListeningData: ReturnType<typeof vi.fn>;
  let setDynamicThemesFromSongPalette: ReturnType<typeof vi.fn>;
  let setStartReason: ReturnType<typeof vi.fn>;
  let toggleSongPlayback: ReturnType<typeof vi.fn>;
  let getSongMock: ReturnType<typeof vi.fn>;
  let getSongFromUnknownSourceMock: ReturnType<typeof vi.fn>;
  let refStartPlay: { current: boolean };
  let endReasonRef: { current: 'finished' | 'user_next' | 'user_previous' | 'user_selected' | 'stopped' | 'app_closed' };
  let trackChanges: string[];
  let setPlayingVersionSpy: ReturnType<typeof vi.spyOn>;

  const onTrackChange = (event: Event) => {
    trackChanges.push((event as CustomEvent<string>).detail);
  };

  function Harness() {
    controller = usePlaybackController({
      t: ((key: string) => key) as never,
      changePromptMenuData: changePromptMenuData as never,
      endReasonRef,
      isImageBasedDynamicThemesEnabled: true,
      recordListeningData: recordListeningData as never,
      refStartPlay,
      setDynamicThemesFromSongPalette: setDynamicThemesFromSongPalette as never,
      setStartReason: setStartReason as never,
      toggleSongPlayback: toggleSongPlayback as never
    });
    return null;
  }

  beforeEach(() => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);

    trackChanges = [];
    player.addEventListener('player/trackchange', onTrackChange);

    changePromptMenuData = vi.fn();
    recordListeningData = vi.fn();
    setDynamicThemesFromSongPalette = vi.fn();
    setStartReason = vi.fn();
    toggleSongPlayback = vi.fn();
    getSongMock = vi.fn();
    getSongFromUnknownSourceMock = vi.fn();
    refStartPlay = { current: false };
    endReasonRef = { current: 'user_selected' };
    setPlayingVersionSpy = vi.spyOn(soundEffects, 'setPlayingVersion').mockImplementation(() => undefined);

    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      audioLibraryControls: { getSong: getSongMock },
      unknownSource: { getSongFromUnknownSource: getSongFromUnknownSourceMock },
      log: { sendToSystemLogs: vi.fn(async () => undefined) },
      userData: { getUserData: vi.fn(async () => undefined) },
      settingsHelpers: { networkStatusChange: vi.fn(async () => undefined) }
    });

    storage.resetLocalStorage();
    dispatch({ type: 'CURRENT_SONG_DATA_CHANGE', data: {} as AudioPlayerData });
    storage.queue.setQueue({ currentSongIndex: null, queue: [], queueType: 'songs' });
    player.src = '';

    host = document.createElement('div');
    root = createRoot(host);
    act(() => root.render(createElement(Harness)));
  });

  afterEach(() => {
    player.removeEventListener('player/trackchange', onTrackChange);
    act(() => root.unmount());
    setPlayingVersionSpy.mockRestore();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it('ignores a late response for A after B has already been applied (all side effects)', async () => {
    const defA: Deferred<AudioPlayerData> = Promise.withResolvers();
    const defB: Deferred<AudioPlayerData> = Promise.withResolvers();
    getSongMock.mockImplementation((id: string) => (id === 'song-a' ? defA.promise : defB.promise));
    storage.queue.setQueue({ currentSongIndex: 0, queue: ['song-a', 'song-b'], queueType: 'songs' });

    const pA = controller.playSong('song-a', true);
    const pB = controller.playSong('song-b', true);

    await act(async () => {
      defB.resolve(makeSong('song-b'));
      await pB;
    });

    expect(store.state.currentSongData.songId).toBe('song-b');
    const srcAfterB = player.src;
    expect(srcAfterB).toContain('song-b.flac');
    expect(trackChanges).toEqual(['song-b']);
    expect(recordListeningData).toHaveBeenCalledTimes(1);
    expect(recordListeningData).toHaveBeenCalledWith('song-b', 180);
    expect(setDynamicThemesFromSongPalette).toHaveBeenCalledTimes(1);
    expect(setPlayingVersionSpy).toHaveBeenCalledTimes(1);
    expect(toggleSongPlayback).toHaveBeenCalledTimes(1);
    expect(store.state.localStorage.queue.currentSongIndex).toBe(1);

    await act(async () => {
      defA.resolve(makeSong('song-a'));
      await pA;
    });

    expect(store.state.currentSongData.songId).toBe('song-b');
    expect(player.src).toBe(srcAfterB);
    expect(trackChanges).toEqual(['song-b']);
    expect(recordListeningData).toHaveBeenCalledTimes(1);
    expect(setDynamicThemesFromSongPalette).toHaveBeenCalledTimes(1);
    expect(setPlayingVersionSpy).toHaveBeenCalledTimes(1);
    expect(toggleSongPlayback).toHaveBeenCalledTimes(1);
    expect(store.state.localStorage.queue.currentSongIndex).toBe(1);
    expect(changePromptMenuData).not.toHaveBeenCalled();
  });

  it('suppresses a late error from A after B succeeded', async () => {
    const defA: Deferred<AudioPlayerData> = Promise.withResolvers();
    const defB: Deferred<AudioPlayerData> = Promise.withResolvers();
    getSongMock.mockImplementation((id: string) => (id === 'song-a' ? defA.promise : defB.promise));

    const pA = controller.playSong('song-a', true);
    const pB = controller.playSong('song-b', true);

    await act(async () => {
      defB.resolve(makeSong('song-b'));
      await pB;
    });
    await act(async () => {
      defA.reject(new Error('SONG_NOT_FOUND'));
      await pA;
    });

    expect(store.state.currentSongData.songId).toBe('song-b');
    expect(changePromptMenuData).not.toHaveBeenCalled();
  });

  it('keeps B failure and never resurrects A when A resolves after B fails', async () => {
    const defA: Deferred<AudioPlayerData> = Promise.withResolvers();
    const defB: Deferred<AudioPlayerData> = Promise.withResolvers();
    getSongMock.mockImplementation((id: string) => (id === 'song-a' ? defA.promise : defB.promise));

    const pA = controller.playSong('song-a', true);
    const pB = controller.playSong('song-b', true);

    await act(async () => {
      defB.reject(new Error('B_FAILED'));
      await pB;
    });
    expect(changePromptMenuData).toHaveBeenCalledTimes(1);

    await act(async () => {
      defA.resolve(makeSong('song-a'));
      await pA;
    });

    expect(store.state.currentSongData.songId).toBeUndefined();
    expect(player.src).toBe('');
    expect(recordListeningData).not.toHaveBeenCalled();
  });

  it('distinguishes A -> B -> A by intent token rather than songId alone', async () => {
    const defA1: Deferred<AudioPlayerData> = Promise.withResolvers();
    const defB: Deferred<AudioPlayerData> = Promise.withResolvers();
    const defA2: Deferred<AudioPlayerData> = Promise.withResolvers();
    let aCalls = 0;
    getSongMock.mockImplementation((id: string) => {
      if (id === 'song-a') return ++aCalls === 1 ? defA1.promise : defA2.promise;
      return defB.promise;
    });

    const pA1 = controller.playSong('song-a', false);
    const pB = controller.playSong('song-b', true);
    const pA2 = controller.playSong('song-a', true);

    await act(async () => {
      defA1.resolve(makeSong('song-a', { title: 'Stale A1' }));
      await pA1;
    });
    expect(store.state.currentSongData.songId).toBeUndefined();

    await act(async () => {
      defB.resolve(makeSong('song-b'));
      await pB;
    });
    expect(store.state.currentSongData.songId).toBeUndefined();

    await act(async () => {
      defA2.resolve(makeSong('song-a', { title: 'Fresh A2' }));
      await pA2;
    });
    expect(store.state.currentSongData.title).toBe('Fresh A2');
    expect(refStartPlay.current).toBe(true);
    expect(recordListeningData).toHaveBeenCalledTimes(1);
  });

  it('invalidates pending A when re-selecting currently playing B and keeps play/pause toggle', async () => {
    const songB = makeSong('song-b');
    dispatch({ type: 'CURRENT_SONG_DATA_CHANGE', data: songB });
    const defA: Deferred<AudioPlayerData> = Promise.withResolvers();
    getSongMock.mockReturnValueOnce(defA.promise);

    const pA = controller.playSong('song-a', true);
    controller.playSong('song-b', true);
    expect(toggleSongPlayback).toHaveBeenCalledTimes(1);

    await act(async () => {
      defA.resolve(makeSong('song-a'));
      await pA;
    });

    expect(store.state.currentSongData.songId).toBe('song-b');
    expect(recordListeningData).not.toHaveBeenCalled();
  });

  it('shares intent between unknown-source file open and library playSong', async () => {
    const defFile: Deferred<AudioPlayerData> = Promise.withResolvers();
    const defLib: Deferred<AudioPlayerData> = Promise.withResolvers();
    getSongFromUnknownSourceMock.mockReturnValueOnce(defFile.promise);
    getSongMock.mockReturnValueOnce(defLib.promise);

    controller.fetchSongFromUnknownSource('E:\\drop\\external.flac');
    const pLib = controller.playSong('song-lib', true);

    await act(async () => {
      defLib.resolve(makeSong('song-lib'));
      await pLib;
    });
    expect(store.state.currentSongData.songId).toBe('song-lib');

    await act(async () => {
      defFile.resolve(makeSong('ext-1', { isKnownSource: false, path: 'http://nemora.localhost/ext.flac' }));
      await Promise.resolve();
    });
    expect(store.state.currentSongData.songId).toBe('song-lib');
    expect(recordListeningData).toHaveBeenCalledTimes(1);
  });

  it('preserves target index for duplicate entries in queue on fast Next -> Next', async () => {
    storage.queue.setQueue({
      currentSongIndex: 0,
      queue: ['song-a', 'song-b', 'song-a', 'song-c'],
      queueType: 'songs'
    });
    dispatch({ type: 'CURRENT_SONG_DATA_CHANGE', data: makeSong('song-a') });

    const defB: Deferred<AudioPlayerData> = Promise.withResolvers();
    const defA2: Deferred<AudioPlayerData> = Promise.withResolvers();
    getSongMock.mockImplementation((id: string) => (id === 'song-b' ? defB.promise : defA2.promise));

    // Next -> index 1 (song-b), then immediately Next -> index 2 (second song-a)
    controller.handleSkipForwardClick('USER_SKIP');
    expect(store.state.localStorage.queue.currentSongIndex).toBe(1);
    controller.handleSkipForwardClick('USER_SKIP');
    expect(store.state.localStorage.queue.currentSongIndex).toBe(2);

    // First Next (song-b) resolves late: must NOT overwrite index 2 or currentSongData
    await act(async () => {
      defB.resolve(makeSong('song-b'));
      await Promise.resolve();
    });
    expect(store.state.localStorage.queue.currentSongIndex).toBe(2);
    expect(store.state.currentSongData.songId).toBe('song-a');

    // Direct helper test: updateQueueOnSongPlay preserves index 2 when song-a is at index 2
    const updated = updateQueueOnSongPlay(
      { currentSongIndex: 2, queue: ['song-a', 'song-b', 'song-a', 'song-c'], queueType: 'songs' },
      'song-a',
      false
    );
    expect(updated.currentSongIndex).toBe(2);
  });

  it('ignores pending playSong after controller unmount', async () => {
    const defA: Deferred<AudioPlayerData> = Promise.withResolvers();
    getSongMock.mockReturnValueOnce(defA.promise);

    const pA = controller.playSong('song-a', true);
    act(() => root.unmount());

    await act(async () => {
      defA.resolve(makeSong('song-a'));
      await pA;
    });
    expect(store.state.currentSongData.songId).toBeUndefined();
    expect(recordListeningData).not.toHaveBeenCalled();
  });

  it('invalidates a pending fetch when shared intent is invalidated (clear/stop) and handles known-source file races', async () => {
    const { createPlaybackIntent } = await import('../src/other/playbackIntent');
    const shared = createPlaybackIntent();
    const invalidated = vi.fn();
    shared.onInvalidate(invalidated);

    function SharedHarness() {
      controller = usePlaybackController({
        t: ((key: string) => key) as never,
        changePromptMenuData: changePromptMenuData as never,
        endReasonRef,
        isImageBasedDynamicThemesEnabled: true,
        playbackIntent: shared,
        recordListeningData: recordListeningData as never,
        refStartPlay,
        setDynamicThemesFromSongPalette: setDynamicThemesFromSongPalette as never,
        setStartReason: setStartReason as never,
        toggleSongPlayback: toggleSongPlayback as never
      });
      return null;
    }

    act(() => root.render(createElement(SharedHarness)));

    const defA: Deferred<AudioPlayerData> = Promise.withResolvers();
    getSongMock.mockReturnValueOnce(defA.promise);
    const pA = controller.playSong('song-a', true);
    shared.invalidate();
    expect(invalidated).toHaveBeenCalled();

    await act(async () => {
      defA.resolve(makeSong('song-a'));
      await pA;
    });
    expect(store.state.currentSongData.songId).toBeUndefined();

    // Known-source file open resolved late after a newer playSong must not mint a new intent
    const defFile: Deferred<AudioPlayerData> = Promise.withResolvers();
    const defKnownFile: Deferred<AudioPlayerData> = Promise.withResolvers();
    const defLib: Deferred<AudioPlayerData> = Promise.withResolvers();
    getSongFromUnknownSourceMock.mockReturnValueOnce(defFile.promise);
    getSongMock.mockImplementation((id: string) =>
      id === 'song-from-file' ? defKnownFile.promise : defLib.promise
    );

    controller.fetchSongFromUnknownSource('E:\\music\\known.flac');
    await act(async () => {
      defFile.resolve(makeSong('song-from-file', { isKnownSource: true }));
      await Promise.resolve();
    });

    const pLib = controller.playSong('song-newer', true);
    await act(async () => {
      defLib.resolve(makeSong('song-newer'));
      await pLib;
    });
    await act(async () => {
      defKnownFile.resolve(makeSong('song-from-file'));
      await Promise.resolve();
    });
    expect(store.state.currentSongData.songId).toBe('song-newer');
    expect(recordListeningData).toHaveBeenCalledTimes(1);
  });
});
