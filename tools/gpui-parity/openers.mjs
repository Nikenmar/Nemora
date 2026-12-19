// The context menus and the dialogs of the parity matrix (docs/gpui/03-parity.md, section 7), each
// opened by the mouse the way a user opens it. The steps are the native build's own (`--input`), in
// the pixels of a 1600 x 900 window, and stand in native.toml under the same ids.
//
//   node tools/redesign/shots.mjs --exe <3.0.5 debug build> --source <copy of the reference profile> \
//     --label openers --out <dir> --fixed-now 1797163200000 --seed 7 --dump-layout --skip-empty \
//     --shots-file tools/gpui-parity/openers.mjs --only <ids>
//
// No step may reach a button that changes the user's files: a song's deletion asks only as long as its
// setting says so, so its dialog is not opened here.

const ABOUT = `S.go('Settings'); for (let i = 0; i < 40 && !document.querySelector('.about-container'); i++) await wait(250); document.querySelector('.about-container').scrollIntoView({ block: 'start' });`;
// The help it opens with is closed first; after a click of the mouse there the page takes no other click.
// The system's folder dialog is not asked: the page alone answers two folders, then the dialog lists
// them; nothing is added. A click from a script lands at the button, as the dialog closes on one
// outside it, and the focus it leaves on the close button is let go, as after the mouse.
export const ADD_FOLDERS = `S.go('Folders'); await wait(900);
  const now = new Date();
  const folder = (path) => ({ path, stats: { lastModifiedDate: now, lastChangedDate: now, fileCreatedDate: now, lastParsedDate: now }, subFolders: [] });
  const folders = window.api.folderData;
  const asked = folders.getFolderStructures;
  folders.getFolderStructures = async () => [folder('E:\\\\Music'), folder('D:\\\\Archive\\\\Live recordings')];
  const press = (pattern) => {
    const button = [...document.querySelectorAll('button')].find((each) => pattern.test(each.textContent));
    const at = button.getBoundingClientRect();
    button.dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: at.x + at.width / 2, clientY: at.y + at.height / 2 }));
  };
  press(/Add folder/i); await wait(1200); press(/Choose folders/i); await wait(1200);
  folders.getFolderStructures = asked;
  document.activeElement?.blur();`;
const EDITOR = `S.go('LyricsEditor', { lyrics: D.lyricLines, songId: D.song.songId, songTitle: D.song.title, isEditingEnhancedSyncedLyrics: false }); await wait(1500); document.querySelector('.prompt-menu-close-btn').click(); await wait(900);`;

/** Menus: the page they open on, then the steps. */
const MENUS = {
  'menu-songs-more': [`S.go('Songs');`, ['click:544,123']],
  'menu-songs-sort': [`S.go('Songs');`, ['click:1530,123']],
  'menu-songs-filter': [`S.go('Songs');`, ['click:1415,123']],
  'menu-song': [`S.go('Songs');`, ['menu:700,190']],
  'menu-song-make': [`S.go('Songs');`, ['menu:700,190', 'click:808,413']],
  'menu-song-switch': [`S.go('Songs');`, ['menu:700,190', 'click:808,443']],
  'menu-song-artist': [`S.go('Songs');`, ['menu:300,190']],
  'menu-album': [`S.go('Albums');`, ['menu:300,250']],
  'menu-artist': [`S.go('Artists');`, ['menu:300,240']],
  'menu-genre': [`S.go('Genres');`, ['menu:420,230']],
  'menu-folder': [`S.go('Folders');`, ['menu:400,185']],
  'menu-playlist': [`S.go('Playlists');`, ['menu:460,250']],
  'menu-playlist-favorites': [`S.go('Playlists');`, ['menu:290,250']],
  'menu-playlist-history': [`S.go('Playlists');`, ['menu:630,250']],
  'menu-playlist-rediscover': [`S.go('Playlists');`, ['menu:800,250']],
  'menu-playlists-page': [`S.go('Playlists');`, ['menu:900,700']],
  'menu-song-cover': [`S.go('SongInfo', { songId: D.song.songId });`, ['menu:352,197']],
  'menu-folder-more': [`S.go('MusicFolderInfo', { folderPath: D.folder });`, ['click:1154,83']],
  'menu-artist-more': [`S.go('ArtistInfo', { artistId: D.artist.artistId, artistName: D.artist.name });`, ['click:1370,752']],
  'menu-relevant-song': [`S.go('Search', { keyword: D.query });`, ['menu:500,280']],
  'menu-relevant-album': [`S.go('Search', { keyword: D.query });`, ['menu:950,280']],
  'menu-tier-item': [`S.go('TierlistEditor', { tierlistId: D.tierlist.tierlistId });`, ['menu:380,250']],
  'menu-tier-more': [`S.go('TierlistEditor', { tierlistId: D.tierlist.tierlistId });`, ['click:714,118']],
  'menu-lyrics-line': [`S.go('Lyrics');`, ['menu:800,247']],
  'menu-queue-more': [`S.go('CurrentQueue');`, ['click:464,123']],
  'menu-lyrics-editor-more': [EDITOR, ['click:1147,88']],
  'menu-recent-search': [`S.go('Search');`, ['menu:820,509']],
  'menu-playlist-song': [`S.go('PlaylistInfo', { playlistId: D.playlist.playlistId });`, ['menu:700,455']],
  'menu-player-cover': [`S.go('Songs');`, ['menu:37,864']],
  'menu-player-title': [`S.go('Songs');`, ['menu:120,855']],
  'menu-player-more': [`S.go('Songs');`, ['click:1568,864']],
  'menu-player-lens': [`S.go('Songs');`, ['menu:680,856']],
  // The last one: the view goes on choosing after it.
  'menu-songs-chosen': [`S.go('Songs');`, ['click:505,123', 'click:900,230', 'click:900,280', 'menu:900,230']],
  // SongCard.tsx: the first card of For you on Home.
  'menu-song-card': [`S.go('Home');`, ['menu:305,465']]
};

/**
 * Dialogs that a button or a menu opens, at their first state. None of them is answered. Those the
 * stands open by name (05-*, 36-*) are in SHOTS.
 */
const DIALOGS = {
  'dialog-new-playlist': [`S.go('Playlists');`, ['click:310,123']],
  'dialog-spotify-import': [`S.go('Playlists');`, ['click:629,123']],
  'dialog-rename-playlist': [`S.go('Playlists');`, ['menu:460,250', 'click:552,481']],
  'dialog-delete-playlist': [`S.go('Playlists');`, ['menu:460,250', 'click:552,611']],
  'dialog-new-tierlist': [`S.go('Tierlists');`, ['click:300,123']],
  'dialog-tier-sources': [`S.go('TierlistEditor', { tierlistId: D.tierlist.tierlistId });`, ['click:649,118']],
  'dialog-delete-tierlist': [`S.go('TierlistEditor', { tierlistId: D.tierlist.tierlistId });`, ['click:714,118', 'click:785,159']],
  'dialog-add-to-playlists': [`S.go('Songs');`, ['menu:700,190', 'click:792,383']],
  'dialog-block-song': [`S.go('Songs');`, ['menu:700,190', 'click:792,703']],
  'dialog-remove-folder': [`S.go('Folders');`, ['menu:400,185', 'click:491,385']],
  'dialog-refresh-rediscover': [`S.go('PlaylistInfo', { playlistId: 'Rediscover' });`, ['click:283,90']],
  'dialog-clear-history': [`S.go('PlaylistInfo', { playlistId: 'History' });`, ['click:290,90']],
  'dialog-reset-app': [ABOUT, ['click:843,697']],
  'dialog-clear-optional': [ABOUT, ['click:997,697']],
  'dialog-block-folder': [`S.go('Folders');`, ['menu:400,185', 'click:491,354']],
  'dialog-lyrics-help-closed': [EDITOR, []],
  'dialog-lyrics-save': [EDITOR, ['click:1236,88']],
  'dialog-lyrics-settings': [EDITOR, ['click:1497,88']],
  'dialog-add-folders': [ADD_FOLDERS, []]
};

/** Cards and their buttons under the mouse. */
const HOVERS = {
  'hover-album': [`S.go('Albums');`, ['hover:300,220']],
  'hover-album-play': [`S.go('Albums');`, ['hover:391,306']],
  'hover-genre': [`S.go('Genres');`, ['hover:480,230']],
  'hover-playlist-play': [`S.go('Playlists');`, ['hover:352,277']],
  'hover-tier-play': [`S.go('TierlistEditor', { tierlistId: D.tierlist.tierlistId });`, ['hover:397,205']]
};

const openers = Object.entries({ ...HOVERS, ...DIALOGS, ...MENUS }).map(([id, [setup, input]]) => ({
  id,
  surface: id.replace(/-/g, ' '),
  setup,
  input,
  inputAfter: 1200,
  settle: 600
}));

export default openers;
