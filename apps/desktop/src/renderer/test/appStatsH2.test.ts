import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${params.count}` : key
  })
}));

import AppStats from '../src/components/SettingsPage/Settings/AppStats';

const flushMicrotasks = async (rounds = 6) => {
  for (let i = 0; i < rounds; i += 1) {
    await Promise.resolve();
  }
};

describe('H2: AppStats batched library counts', () => {
  let container: HTMLDivElement;
  let root: Root | null = null;

  beforeEach(() => {
    (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    if (root) {
      act(() => {
        root?.unmount();
      });
    }
    root = null;
    container.remove();
    vi.restoreAllMocks();
  });

  it('loads all five counts in a single IPC call without touching the five full-collection methods', async () => {
    const getLibraryCounts = vi.fn(async () => ({
      songs: 1795,
      artists: 623,
      albums: 1196,
      genres: 66,
      playlists: 5
    }));
    const getAllSongs = vi.fn();
    const getArtistData = vi.fn();
    const getAlbumData = vi.fn();
    const getGenresData = vi.fn();
    const getPlaylistData = vi.fn();

    (window as unknown as { api: unknown }).api = {
      audioLibraryControls: { getLibraryCounts, getAllSongs },
      artistsData: { getArtistData },
      albumsData: { getAlbumData },
      genresData: { getGenresData },
      playlistsData: { getPlaylistData }
    };

    await act(async () => {
      root!.render(createElement(AppStats));
      await flushMicrotasks();
    });

    expect(getLibraryCounts).toHaveBeenCalledTimes(1);
    expect(getAllSongs).not.toHaveBeenCalled();
    expect(getArtistData).not.toHaveBeenCalled();
    expect(getAlbumData).not.toHaveBeenCalled();
    expect(getGenresData).not.toHaveBeenCalled();
    expect(getPlaylistData).not.toHaveBeenCalled();

    const wrapper = container.querySelector('[data-stats-status]');
    expect(wrapper?.getAttribute('data-stats-status')).toBe('ready');
    const titles = Array.from(container.querySelectorAll('span[title]')).map((el) =>
      el.getAttribute('title')
    );
    expect(titles).toEqual([
      '1795 songs',
      '623 artists',
      '1196 albums',
      '5 playlists',
      '66 genres'
    ]);

    // Rescan update refreshes counts once while Settings stays open.
    getLibraryCounts.mockResolvedValueOnce({
      songs: 1796,
      artists: 624,
      albums: 1197,
      genres: 66,
      playlists: 6
    });
    await act(async () => {
      document.dispatchEvent(
        new CustomEvent('app/dataUpdates', {
          detail: [
            { dataType: 'songs', eventData: [] },
            { dataType: 'artists', eventData: [] },
            { dataType: 'playlists', eventData: [] }
          ]
        })
      );
      await flushMicrotasks();
    });
    expect(getLibraryCounts).toHaveBeenCalledTimes(2);
    expect(container.querySelector('span[title="1796 songs"]')).not.toBeNull();
  });

  it('does not display five zeroes on failure and ignores late responses after unmount', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const getLibraryCounts = vi.fn().mockRejectedValueOnce(new Error('db busy'));

    (window as unknown as { api: unknown }).api = {
      audioLibraryControls: { getLibraryCounts }
    };

    await act(async () => {
      root!.render(createElement(AppStats));
      await flushMicrotasks();
    });

    const wrapper = container.querySelector('[data-stats-status]');
    expect(wrapper?.getAttribute('data-stats-status')).toBe('error');
    // Must show placeholder dashes rather than five zeroes.
    const values = Array.from(container.querySelectorAll('.text-section')).map(
      (el) => el.textContent
    );
    expect(values).toEqual(['—', '—', '—', '—', '—']);
    expect(container.querySelector('span[title="0 songs"]')).toBeNull();
    expect(errorSpy).toHaveBeenCalledTimes(1);

    // Unmount while a second request is in flight: late resolution must be ignored cleanly.
    let resolveLate!: (value: LibraryCounts) => void;
    getLibraryCounts.mockImplementationOnce(
      () =>
        new Promise<LibraryCounts>((resolve) => {
          resolveLate = resolve;
        })
    );
    await act(async () => {
      root!.unmount();
      root = createRoot(container);
      root.render(createElement(AppStats));
    });
    await act(async () => {
      root!.unmount();
      root = null;
      resolveLate({ songs: 10, artists: 2, albums: 3, genres: 1, playlists: 3 });
      await flushMicrotasks();
    });
  });
});
