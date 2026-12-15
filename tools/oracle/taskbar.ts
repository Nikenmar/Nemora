/*
 * Oracle: Windows taskbar thumbnail buttons (`platform/api/taskbar-buttons.ts`) and window title
 * (`App.tsx:625-631` and `app/usePlayerListeners.ts:29-45, 69-72, 115-116`, 3.0.5).
 * Regenerate with `tools/oracle/run.ps1 -Name taskbar -Old E:\NemoraReborn\apps\desktop`.
 */
import { calls } from './taskbar/ipc';
import { setTaskbarPlaybackState, startTaskbarButtons } from './taskbar/api/taskbar-buttons';

type Any = any;

const mediaListeners: (() => void)[] = [];
const darkQuery = {
  matches: false,
  addEventListener: (_event: string, listener: () => void) => {
    mediaListeners.push(listener);
  }
};

const titleWrites: string[] = [];
let currentTitle = 'Nemora';
const doc = {
  get title() {
    return currentTitle;
  },
  set title(next: string) {
    currentTitle = next;
    titleWrites.push(next);
  }
};

Object.assign(globalThis, {
  window: {
    matchMedia: (query: string) => (query === '(prefers-color-scheme: dark)' ? darkQuery : undefined)
  },
  document: doc
});

let currentSongData: Any = {};
const player = new EventTarget();

// Exact listeners from usePlayerListeners.ts:29-45, 69-72, 115-116 and App.tsx:625-631.
const addSongTitleToTitleBar = () => {
  if (currentSongData.title && currentSongData.artists)
    document.title = `${currentSongData.title} - ${
      Array.isArray(currentSongData.artists) && currentSongData.artists.map((artist: Any) => artist.name).join(', ')
    }`;
};
const displayDefaultTitleBar = () => {
  document.title = `Nemora`;
};

player.addEventListener('play', () => setTaskbarPlaybackState(true));
player.addEventListener('pause', () => setTaskbarPlaybackState(false));
player.addEventListener('play', addSongTitleToTitleBar);
player.addEventListener('pause', displayDefaultTitleBar);

type Step =
  | { op: 'start' }
  | { op: 'theme'; dark: boolean }
  | { op: 'song'; song: Any }
  | { op: 'event'; event: string };

const steps: Step[] = [
  { op: 'start' },
  { op: 'theme', dark: true },
  { op: 'start' },
  { op: 'song', song: { title: '春の夜', artists: [{ name: 'Кино' }, { name: '星野源' }] } },
  { op: 'event', event: 'play' },
  { op: 'event', event: 'seeked' },
  { op: 'event', event: 'durationchange' },
  { op: 'theme', dark: false },
  { op: 'event', event: 'pause' },
  { op: 'theme', dark: true },
  // Missing artists -> title is NOT written.
  { op: 'song', song: { title: 'NoArtists' } },
  { op: 'event', event: 'play' },
  // Empty title -> title is NOT written.
  { op: 'song', song: { title: '', artists: [{ name: 'A' }] } },
  { op: 'event', event: 'play' },
  // Empty artists array -> truthy, yields "EmptyList - ".
  { op: 'song', song: { title: 'EmptyList', artists: [] } },
  { op: 'event', event: 'play' },
  // Empty artist name in the middle -> NOT filtered out.
  { op: 'song', song: { title: 'Gap', artists: [{ name: 'A' }, { name: '' }, { name: 'B' }] } },
  { op: 'event', event: 'play' },
  // Malformed truthy non-array artists -> yields "Malformed - false".
  { op: 'song', song: { title: 'Malformed', artists: 'not-an-array' } },
  { op: 'event', event: 'play' },
  // Pause resets title back to "Nemora".
  { op: 'event', event: 'pause' },
  // Large title and many artists.
  { op: 'song', song: { title: 'Я'.repeat(2048), artists: Array.from({ length: 50 }, (_, i) => ({ name: `Исполнитель ${i}` })) } },
  { op: 'event', event: 'play' },
  { op: 'event', event: 'pause' }
];

const results = steps.map((step) => {
  calls.length = 0;
  titleWrites.length = 0;
  if (step.op === 'start') {
    startTaskbarButtons();
  } else if (step.op === 'theme') {
    darkQuery.matches = step.dark;
    mediaListeners.forEach((fn) => fn());
  } else if (step.op === 'song') {
    currentSongData = step.song;
  } else if (step.op === 'event') {
    player.dispatchEvent(new Event(step.event));
  }
  return {
    step,
    buttons: calls.splice(0),
    titles: titleWrites.splice(0),
    currentTitle
  };
});

process.stdout.write(JSON.stringify(results));
