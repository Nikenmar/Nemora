/**
 * The motion frames of the parity stand (docs/gpui/03-parity.md, section 8): what `shots.mjs
 * --films-file` shoots of 3.0.5. `films.py` beside it sets the same motion going in the native build
 * and compares the frames.
 */
import { ADD_FOLDERS } from './openers.mjs';

const share = (ms) => [0, 0.25, 0.5, 0.75, 1].map((part) => Math.round(part * ms));
const songs = `S.go('Songs'); await wait(1500);`;
const menu = `await contextMenuOn(['[data-index="2"]']);`;
/** The list of the page goes down by that many pixels at once. */
const scrollList = (top) => `document.querySelector('[data-virtuoso-scroller]').scrollTo({ top: ${top}, behavior: 'instant' });`;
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
  // The cover of the album clicked travels into the hero header of its page. In 3.0.5 it does not:
  // the new page has no hero cover when its picture is taken, on the first visit and on the next,
  // so the tile's cover fades where it was (an accepted deviation, STATUS).
  {
    id: 'hero-flight',
    setup: `S.go('Albums'); await wait(1500); document.querySelector('.album-cover-and-play-btn-container').click(); await wait(1500); document.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', code: 'ArrowLeft', altKey: true, bubbles: true })); await wait(1500);`,
    go: `document.querySelector('.album-cover-and-play-btn-container').click();`,
    at: share(360)
  },
  // "Add to queue" from a song's menu: its cover flies to the queue button, which bumps.
  {
    id: 'to-queue',
    setup: `${songs} ${menu} await wait(400);`,
    go: `[...document.querySelectorAll('.menu-item')].find((item) => item.textContent.includes('Add to queue')).click();`,
    at: share(760)
  },
  // Scroll-linked: the header of a list settles over its first 120 px, a hero fades as it leaves.
  { id: 'settle-60', setup: songs, go: scrollList(60), at: [300], still: true },
  { id: 'settle-120', setup: songs, go: scrollList(120), at: [300], still: true },
  {
    id: 'hero-leave',
    setup: `S.go('Genres'); await wait(1500); document.querySelector('.genre').click(); await wait(1500);`,
    go: scrollList(150),
    at: [300],
    still: true
  },
  // Under the mouse on Home the disc looks out of its jacket and the covers of the mix turn.
  { id: 'disc-out', setup: `S.go('Home'); await wait(1500);`, input: [{ hover: '.album-sleeve' }], go: '', at: [300], still: true },
  { id: 'mix-turn', setup: `S.go('Home'); await wait(1500);`, input: [{ hover: '.mix-open' }], go: '', at: [300], still: true },
  // A folder of the dialog that adds them is left out under the mouse: its box empties and its row
  // fades. The click lands on the box, as the dialog closes on one outside it.
  {
    id: 'folder-uncheck',
    setup: ADD_FOLDERS,
    input: ['hover:426,411'],
    go: `const box = document.querySelector('#prompt-menu .checkmark'); const at = box.getBoundingClientRect();
      box.dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: at.x + at.width / 2, clientY: at.y + at.height / 2 }));`,
    at: share(150)
  },
  // Last: the song goes on playing (muted) after it.
  { id: 'play-press', setup: songs, go: `document.querySelector('.play-pause-btn').click();`, at: share(180) }
];
