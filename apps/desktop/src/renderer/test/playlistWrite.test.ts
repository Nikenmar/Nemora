import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async () => () => undefined)
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key
  })
}));

import AddSongsToPlaylistsPrompt from '../src/components/SongsPage/AddSongsToPlaylistsPrompt';
import { AppUpdateContext, type AppUpdateContextType } from '../src/contexts/AppUpdateContext';

type Deferred<T> = ReturnType<typeof Promise.withResolvers<T>>;

const makePlaylist = (playlistId: string, name: string, songs: string[] = []): Playlist => ({
  playlistId,
  name,
  songs,
  createdDate: new Date(0),
  artworkPaths: { isDefaultArtwork: true, artworkPath: '', optimizedArtworkPath: '' },
  isArtworkAvailable: false
});

describe('S3: truthful playlist write API and prompt', () => {
  let host: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    host = document.createElement('div');
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it('playlistsData.addSongsToPlaylist awaits inner IPC and propagates rejection without unhandledrejection', async () => {
    const core = await import('@tauri-apps/api/core');
    const invokeMock = vi.mocked(core.invoke);
    const deferred: Deferred<{ playlistId: string; added: number; alreadyPresent: number }> =
      Promise.withResolvers();
    let rejectAdd = false;

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'app_hydrate') return {};
      if (command === 'playlist_add_songs') {
        if (rejectAdd) throw 'PLAYLIST_NOT_FOUND';
        return deferred.promise;
      }
      return undefined;
    });

    window.localStorage.setItem('nemora2:localStorageMigrated', '1');
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: 'main' },
        currentWebview: { windowLabel: 'main', label: 'main' }
      }
    };
    const { hydrateRuntime } = await import('@platform/runtime');
    await hydrateRuntime();
    const { playlistsData } = await import('@platform/api/playlists-data');

    let settled = false;
    const outer = playlistsData.addSongsToPlaylist('pl-1', ['s1']).then((res) => {
      settled = true;
      return res;
    });
    await Promise.resolve();
    expect(settled).toBe(false);

    deferred.resolve({ playlistId: 'pl-1', added: 1, alreadyPresent: 0 });
    const res = await outer;
    expect(settled).toBe(true);
    expect(res).toEqual({ success: true, playlistId: 'pl-1', added: 1, alreadyPresent: 0 });

    // Rejection case: must reject to caller and never cause an unhandledrejection
    const unhandled: unknown[] = [];
    const onUnhandled = (e: PromiseRejectionEvent) => unhandled.push(e.reason);
    window.addEventListener('unhandledrejection', onUnhandled);
    rejectAdd = true;
    await expect(playlistsData.addSongsToPlaylist('missing-pl', ['s1'])).rejects.toThrow(
      'PLAYLIST_NOT_FOUND'
    );
    await new Promise((r) => setTimeout(r, 0));
    window.removeEventListener('unhandledrejection', onUnhandled);
    expect(unhandled).toHaveLength(0);
  });

  it('handles partial failure across playlists, keeps only failed selected for retry, and blocks double submit', async () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const addNewNotifications = vi.fn();
    const changePromptMenuData = vi.fn();
    const defPl1: Deferred<{ success: boolean; playlistId: string; added: number; alreadyPresent: number }> =
      Promise.withResolvers();
    const defPl2: Deferred<{ success: boolean; playlistId: string; added: number; alreadyPresent: number }> =
      Promise.withResolvers();

    const addSongsToPlaylist = vi.fn((playlistId: string) => {
      if (playlistId === 'pl-1') return defPl1.promise;
      if (playlistId === 'pl-2') return defPl2.promise;
      return Promise.resolve({ success: true, playlistId, added: 1, alreadyPresent: 0 });
    });
    const toggleLikeSongs = vi.fn(async () => ({ likes: ['s1'], dislikes: [] }));

    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      playlistsData: {
        getPlaylistData: vi.fn(async () => [
          makePlaylist('pl-1', 'Alpha'),
          makePlaylist('pl-2', 'Beta')
        ]),
        addSongsToPlaylist
      },
      playerControls: { toggleLikeSongs },
      log: { sendToSystemLogs: vi.fn(async () => undefined) }
    });

    const ctx = {
      addNewNotifications,
      changePromptMenuData
    } as unknown as AppUpdateContextType;

    await act(async () => {
      root.render(
        createElement(
          AppUpdateContext.Provider,
          { value: ctx },
          createElement(AddSongsToPlaylistsPrompt, { songIds: ['s1', 's2'] })
        )
      );
      await Promise.resolve();
    });

    // Select both playlists
    const cards = Array.from(host.querySelectorAll('.playlist')) as HTMLElement[];
    expect(cards).toHaveLength(2);
    act(() => {
      cards[0].click();
      cards[1].click();
    });

    const submitBtn = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('song.addToPlaylists')
    ) as HTMLButtonElement;
    expect(submitBtn).toBeDefined();

    // Double click submit: only one batch of calls fires
    act(() => {
      submitBtn.click();
      submitBtn.click();
    });
    expect(addSongsToPlaylist).toHaveBeenCalledTimes(2);

    // pl-1 succeeds, pl-2 fails -> partial failure notice, dialog stays open, only pl-2 remains selected
    await act(async () => {
      defPl1.resolve({ success: true, playlistId: 'pl-1', added: 2, alreadyPresent: 0 });
      defPl2.reject(new Error('PLAYLIST_NOT_FOUND'));
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(changePromptMenuData).not.toHaveBeenCalled();
    expect(addNewNotifications).toHaveBeenCalledTimes(1);
    expect(addNewNotifications.mock.calls[0][0][0].content).toContain('partialAddFailure');
    expect(addNewNotifications.mock.calls[0][0][0].content).toContain('"succeededCount":1');
    expect(addNewNotifications.mock.calls[0][0][0].content).toContain('"failedCount":1');

    // Retry now sends ONLY pl-2
    addSongsToPlaylist.mockResolvedValueOnce({
      success: true,
      playlistId: 'pl-2',
      added: 2,
      alreadyPresent: 0
    });
    await act(async () => {
      submitBtn.click();
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(addSongsToPlaylist).toHaveBeenCalledTimes(3);
    expect(addSongsToPlaylist.mock.calls[2][0]).toBe('pl-2');
    expect(changePromptMenuData).toHaveBeenCalledWith(false);
    errSpy.mockRestore();
  });

  it('treats success:false as failure and ignores completion after unmount', async () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const addNewNotifications = vi.fn();
    const changePromptMenuData = vi.fn();
    const addSongsToPlaylist = vi.fn(async () => ({
      success: false,
      playlistId: 'pl-1',
      added: 0,
      alreadyPresent: 0
    }));

    vi.stubGlobal('api', {
      properties: { isInDevelopment: false },
      playlistsData: {
        getPlaylistData: vi.fn(async () => [makePlaylist('pl-1', 'Alpha')]),
        addSongsToPlaylist
      },
      playerControls: { toggleLikeSongs: vi.fn(async () => ({ likes: [], dislikes: [] })) },
      log: { sendToSystemLogs: vi.fn(async () => undefined) }
    });

    const ctx = {
      addNewNotifications,
      changePromptMenuData
    } as unknown as AppUpdateContextType;

    await act(async () => {
      root.render(
        createElement(
          AppUpdateContext.Provider,
          { value: ctx },
          createElement(AddSongsToPlaylistsPrompt, { songIds: ['s1'] })
        )
      );
      await Promise.resolve();
    });

    act(() => (host.querySelector('.playlist') as HTMLElement).click());
    const submitBtn = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('song.addToPlaylists')
    ) as HTMLButtonElement;

    await act(async () => {
      submitBtn.click();
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(changePromptMenuData).not.toHaveBeenCalled();
    expect(addNewNotifications.mock.calls[0][0][0].content).toContain('addFailed');

    // Unmount while pending should not notify or close
    const pending: Deferred<{ success: boolean; playlistId: string; added: number; alreadyPresent: number }> =
      Promise.withResolvers();
    addSongsToPlaylist.mockReturnValueOnce(pending.promise);
    act(() => submitBtn.click());
    act(() => root.unmount());
    await act(async () => {
      pending.resolve({ success: true, playlistId: 'pl-1', added: 1, alreadyPresent: 0 });
      await Promise.resolve();
    });
    expect(addNewNotifications).toHaveBeenCalledTimes(1);
    expect(changePromptMenuData).not.toHaveBeenCalled();
    errSpy.mockRestore();
  });
});
