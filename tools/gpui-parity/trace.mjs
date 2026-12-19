/**
 * The state trace of the parity stand (docs/gpui/03-parity.md, section 8): steps of the mouse and the
 * keys, and what the app says of itself after each. `shots.mjs --trace` walks them in 3.0.5 over the
 * three songs of the native tests and writes `trace.json`; `tests/trace.rs` of the native build walks
 * the same file and must come to the same state after every step. How to shoot it again: README.md.
 *
 * Plain words are `Cdp.step`'s, in the pixels of a 1600 x 900 window. The song is paused early: the
 * place in it can then be compared, and it does not end in one build only.
 */
const row = (at) => `390,${[180, 230, 279][at]}`;

/** Where it begins: the page of songs, nothing chosen. */
export const setup = `S.go('Songs'); await wait(1500);`;

export const steps = [
  // The player.
  // From the fifth step on the song stands still: the two builds take their steps at another pace, and
  // a song that plays on ends in one and not in the other. Ten seconds forward that would pass the end
  // are not taken; back, the start is as far as it goes.
  `double:${row(1)}`, 'key:ctrl-right', 'key:space', 'key:ctrl-left', 'key:space', 'key:shift-left',
  'key:shift-right', 'key:shift-right', 'key:shift-left', 'key:shift-left', 'key:shift-right',
  'key:ctrl-up', 'key:ctrl-down', 'key:ctrl-down', 'key:ctrl-m', 'key:ctrl-m',
  'key:ctrl-t', 'key:ctrl-t', 'key:ctrl-t', 'key:ctrl-h', 'key:ctrl-h', 'key:ctrl-s', 'key:ctrl-s',
  'key:ctrl-]', 'key:ctrl-]', 'key:ctrl-[', 'key:ctrl-\\', 'key:ctrl-y', 'key:ctrl-y',
  // The pages.
  'key:ctrl-l', 'key:ctrl-l', 'key:ctrl-q', 'key:ctrl-l', 'key:ctrl-q', 'key:ctrl-q', 'key:alt-left', 'key:alt-left',
  'key:alt-right', 'key:alt-home', 'key:alt-left',
  // What is chosen in a list. In 3.0.5 Ctrl+A chooses the rows only once the page has the focus: a
  // click on a row gives it.
  'key:alt-home', `click:100,137`, 'key:ctrl-a', 'key:escape', `click:${row(2)}`, 'key:ctrl-a', 'key:alt-home',
  'click:100,137',
  // A dialog keeps the plain keys to itself.
  'key:ctrl-/', 'key:space', 'key:shift-right', 'key:ctrl-m', 'key:ctrl-m', 'key:escape', 'key:space', 'key:space',
  // A field keeps the keys it edits with; the other keys with Ctrl go on to the app.
  'key:ctrl-f', 'type:one two', 'key:space', 'type:three', 'key:ctrl-left', 'type:x', 'key:shift-home', 'type:y',
  'key:ctrl-a', 'type:z', 'key:ctrl-z', 'key:ctrl-y', 'key:ctrl-up', 'key:ctrl-m', 'key:ctrl-m', 'key:escape',
  'key:escape', 'key:alt-left',
  // The mini player.
  'key:ctrl-n', 'key:ctrl-m', 'key:ctrl-m', 'key:ctrl-up', 'key:ctrl-n'
];

/** What the app says of itself, as the body of an async function in the page. */
export const state = `
  const of = (selector) => document.querySelector(selector);
  const kept = JSON.parse(localStorage.getItem('localStorage')).playback;
  const id = kept.currentSong?.songId;
  const song = id ? (await api.audioLibraryControls.getAllSongs('aToZ')).data.find((song) => song.songId === id) : undefined;
  const dialog = of('dialog[open]');
  // The place in the song as the player tells the view next: the time shown is a second late at most.
  const time = await new Promise((done) => {
    const heard = (event) => done(event.detail);
    document.addEventListener('player/positionChange', heard, { once: true });
    setTimeout(() => done(null), 1500);
  });
  return {
    page: S.currentPage(),
    shape: of('.mini-player') ? 'mini' : of('.full-screen-player') ? 'full' : 'normal',
    song: song?.title ?? '',
    isLiked: !!song?.isAFavorite,
    isPlaying: of('.play-pause-btn .ms-icon')?.textContent.trim() === 'pause',
    seconds: time ?? null,
    volume: kept.volume.value,
    // The stored copy of the mute is written later than the others: the button shows the state's.
    isMuted: of('.volume-btn .ms-icon')?.textContent.trim() === 'volume_off',
    repeat: String(kept.isRepeating),
    isShuffling: !!kept.isShuffling,
    rate: kept.playbackRate,
    isDark: document.body.classList.contains('dark'),
    hasDialog: !!dialog,
    // A chosen row has the soft accent; the list shows no boxes.
    chosen: document.querySelectorAll('[data-shot="song-row"].bg-accent-soft').length,
    search: S.currentPage() === 'Search' ? of('.title-bar-search input').value : '',
    // The button that clears them all is a .notification too.
    notices: [...document.querySelectorAll('.notification .message-container')].map((message) => message.textContent.trim())
  };`;
