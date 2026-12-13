import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { usePlaylist, usePlaylistSongs } from '../src/hooks/usePlaylist';

vi.mock('../src/store', () => ({ store: {} }));

const playlist = (...songs: string[]) => [{ playlistId: 'Rediscover', songs }];
const getPlaylistData = vi.fn(async () => playlist('c', 'a', 'b'));
const getSongInfo = vi.fn(async (ids: string[], _order: string, _filter: string, limit?: number) =>
  [...ids].sort().slice(0, limit).map((songId) => ({ songId }))
);

function Preview() {
  const data = usePlaylist('Rediscover');
  const songs = usePlaylistSongs(data?.songs, 'aToZ', 'notSelected', 2);
  return songs.map((s) => s.songId).join(',');
}

const refresh = () =>
  act(async () => {
    document.dispatchEvent(
      new CustomEvent('app/dataUpdates', {
        detail: [{ dataType: 'playlists/rediscover', eventData: [] }]
      })
    );
  });

describe('Rediscover on Home', () => {
  let host: HTMLDivElement;
  let root: Root;
  beforeEach(() => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    vi.stubGlobal('api', {
      playlistsData: { getPlaylistData },
      audioLibraryControls: { getSongInfo }
    });
    host = document.createElement('div');
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it('sorts the entire playlist before limiting the preview and follows updates without a remount', async () => {
    await act(async () => root.render(createElement(Preview)));
    expect(getSongInfo).toHaveBeenCalledWith(['c', 'a', 'b'], 'aToZ', 'notSelected', 2, false);
    expect(host.textContent).toBe('a,b');

    getPlaylistData.mockResolvedValueOnce(playlist('y', 'x'));
    await refresh();
    expect(host.textContent).toBe('x,y');

    getPlaylistData.mockResolvedValueOnce(playlist());
    await refresh();
    expect(host.textContent).toBe('');
  });

  it('ignores an older playlist that arrives after a refresh', async () => {
    const earlier = Promise.withResolvers<ReturnType<typeof playlist>>();
    getPlaylistData.mockReturnValueOnce(earlier.promise);
    await act(async () => root.render(createElement(Preview)));
    await refresh();
    await act(async () => earlier.resolve(playlist('old')));
    expect(host.textContent).toBe('a,b');
  });

  it('ignores tracks from a superseded playlist even if their lookup finishes last', async () => {
    const earlier = Promise.withResolvers<{ songId: string }[]>();
    getSongInfo.mockReturnValueOnce(earlier.promise);
    await act(async () => root.render(createElement(Preview)));
    getPlaylistData.mockResolvedValueOnce(playlist('new'));
    await refresh();
    await act(async () => earlier.resolve([{ songId: 'old' }]));
    expect(host.textContent).toBe('new');
  });
});
