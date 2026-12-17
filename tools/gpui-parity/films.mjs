/**
 * The motion frames of the parity stand (docs/gpui/03-parity.md, section 8): what `shots.mjs
 * --films-file` shoots of 3.0.5. `films.py` beside it sets the same motion going in the native build
 * and compares the frames.
 */
const share = (ms) => [0, 0.25, 0.5, 0.75, 1].map((part) => Math.round(part * ms));
const songs = `S.go('Songs'); await wait(1500);`;
const menu = `await contextMenuOn(['[data-index="2"]']);`;
/** What a timer takes away at the end of its motion is still there at the moments to be shot. */
const hold = `const later = window.setTimeout; window.setTimeout = (f, ms, ...a) => (ms >= 100 && ms < 250 ? 0 : later(f, ms, ...a));`;

export default [
  { id: 'dialog-in', setup: songs, go: `S.prompt('shortcuts');`, at: share(180) },
  { id: 'dialog-out', setup: `${songs} S.prompt('shortcuts');`, go: `document.querySelector('.prompt-menu-close-btn').click();`, at: share(120) },
  { id: 'menu-in', setup: songs, go: menu, at: share(140) },
  { id: 'menu-out', setup: `${songs} ${menu}`, go: `document.body.click();`, at: share(90) },
  { id: 'sound-panel-in', setup: songs, go: `document.querySelector('.sound-btn').click();`, at: share(180) },
  {
    id: 'sound-panel-out',
    setup: `${songs} document.querySelector('.sound-btn').click();`,
    go: `${hold} document.querySelector('.sound-btn').click();`,
    at: share(130)
  },
  {
    id: 'page-forward',
    setup: `S.go('Artists'); await wait(1500); ${songs}`,
    go: `S.go('Artists');`,
    at: share(260)
  },
  {
    id: 'page-back',
    setup: `S.go('Artists'); await wait(1500); ${songs}`,
    go: `document.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', code: 'ArrowLeft', altKey: true, bubbles: true }));`,
    at: share(260)
  },
  {
    // The heart of the song that plays, from not liked; the ring lasts longest.
    id: 'heart-press',
    setup: `${songs} if (document.querySelector('.like-btn .ms-icon-filled')) { document.querySelector('.like-btn').click(); await wait(800); }`,
    go: `document.querySelector('.like-btn').click();`,
    at: share(520)
  },
  // The cover travels into the full-screen player and back; the rest fades.
  { id: 'full-in', setup: songs, go: `S.updatePlayerType('full');`, at: share(360) },
  { id: 'full-out', setup: `${songs} S.updatePlayerType('full'); await wait(1500);`, go: `S.updatePlayerType('normal');`, at: share(360) },
  // Another song comes: the bar hands over, its light and the page's change with it.
  { id: 'track-change', setup: songs, go: `S.playSong('eslh6p7lmp4pbvef65ar5wg654', false);`, at: share(560) },
  // Last: the song goes on playing (muted) after it.
  { id: 'play-press', setup: songs, go: `document.querySelector('.play-pause-btn').click();`, at: share(180) }
];
