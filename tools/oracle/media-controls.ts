/*
 * Oracle: Windows SMTC updates as the web view builds and fires them (`other/systemMedia.ts` and
 * the `updateMediaSessionMetaData` effect in `App.tsx`, 3.0.5).
 * Regenerate with `tools/oracle/run.ps1 -Name media-controls -Old E:\NemoraReborn\apps\desktop`.
 */
import { calls } from './media-controls/ipc';
import { updateSystemMedia } from './media-controls/other/systemMedia';

type Any = any;

const encodeNumber = (n: number): number | string =>
  Number.isNaN(n) ? 'NaN' : n === Infinity ? 'Infinity' : n === -Infinity ? '-Infinity' : Object.is(n, -0) ? '-0' : n;

const fallbacksEn = { artist: 'Unknown artist', album: 'Unknown album' };
const fallbacksRu = { artist: 'Неизвестный исполнитель', album: 'Неизвестный альбом' };

const directInputs: {
  label: string;
  song: Any;
  duration: number;
  position: number;
  playing: boolean;
  fallbacks: { artist: string; album: string };
}[] = [
  { label: 'undefined song', song: undefined, duration: 200, position: 10, playing: true, fallbacks: fallbacksEn },
  { label: 'empty song', song: {}, duration: 200, position: 10, playing: true, fallbacks: fallbacksEn },
  { label: 'empty title', song: { title: '', artists: [{ name: 'A' }], album: { name: 'Alb' }, artworkPath: 'http://nemora.localhost/a.png' }, duration: 200, position: 10, playing: true, fallbacks: fallbacksEn },
  { label: 'unicode full', song: { title: '春の夜 — Кино', artists: [{ name: 'Виктор Цой' }, { name: '星野源' }], album: { name: 'Звезда по имени Солнце' }, artworkPath: 'http://nemora.localhost/cover.jpg' }, duration: 245.5, position: 120.25, playing: true, fallbacks: fallbacksRu },
  { label: 'empty artists array', song: { title: 'Solo', artists: [], album: { name: 'EP' } }, duration: 180, position: 0, playing: false, fallbacks: fallbacksEn },
  { label: 'missing artists and album', song: { title: 'Track' }, duration: 100, position: 50, playing: true, fallbacks: fallbacksRu },
  { label: 'single empty artist name', song: { title: 'Blank', artists: [{ name: '' }], album: { name: '' }, artworkPath: '' }, duration: 100, position: 50, playing: false, fallbacks: fallbacksEn },
  { label: 'two empty artist names', song: { title: 'Comma', artists: [{ name: '' }, { name: '' }], album: null, artworkPath: null }, duration: 100, position: 50, playing: true, fallbacks: fallbacksEn },
  { label: 'middle empty artist name', song: { title: 'Gap', artists: [{ name: 'A' }, { name: '' }, { name: 'B' }], album: { name: 'X' } }, duration: 100, position: 50, playing: true, fallbacks: fallbacksEn },
  { label: 'missing artist name field', song: { title: 'NoName', artists: [{}], album: {} }, duration: 100, position: 50, playing: true, fallbacks: fallbacksEn },
  { label: 'duration zero', song: { title: 'Stream' }, duration: 0, position: 42, playing: true, fallbacks: fallbacksEn },
  { label: 'duration negative zero', song: { title: 'NegZeroDur' }, duration: -0, position: 42, playing: true, fallbacks: fallbacksEn },
  { label: 'duration negative', song: { title: 'NegDur' }, duration: -10, position: 5, playing: true, fallbacks: fallbacksEn },
  { label: 'duration NaN', song: { title: 'NanDur' }, duration: NaN, position: 5, playing: true, fallbacks: fallbacksEn },
  { label: 'duration Infinity', song: { title: 'InfDur' }, duration: Infinity, position: 5, playing: true, fallbacks: fallbacksEn },
  { label: 'duration -Infinity', song: { title: 'NegInfDur' }, duration: -Infinity, position: 5, playing: true, fallbacks: fallbacksEn },
  { label: 'position negative', song: { title: 'NegPos' }, duration: 100, position: -5, playing: true, fallbacks: fallbacksEn },
  { label: 'position negative zero', song: { title: 'NegZeroPos' }, duration: 100, position: -0, playing: true, fallbacks: fallbacksEn },
  { label: 'position NaN', song: { title: 'NanPos' }, duration: 100, position: NaN, playing: true, fallbacks: fallbacksEn },
  { label: 'position Infinity', song: { title: 'InfPos' }, duration: 100, position: Infinity, playing: true, fallbacks: fallbacksEn },
  { label: 'position -Infinity', song: { title: 'NegInfPos' }, duration: 100, position: -Infinity, playing: true, fallbacks: fallbacksEn },
  { label: 'position past duration', song: { title: 'Clamped' }, duration: 100, position: 150.75, playing: false, fallbacks: fallbacksEn },
  { label: 'position equals duration', song: { title: 'AtEnd' }, duration: 100, position: 100, playing: false, fallbacks: fallbacksEn },
  { label: 'large title and artists', song: { title: 'Я'.repeat(2048), artists: Array.from({ length: 80 }, (_, i) => ({ name: `Artist ${i}` })), album: { name: '曲'.repeat(512) }, artworkPath: 'https://example.org/art.webp' }, duration: 36000.5, position: 12345.678, playing: true, fallbacks: fallbacksEn }
];

const direct = directInputs.map((input) => {
  calls.length = 0;
  updateSystemMedia(
    input.song,
    { duration: input.duration, position: input.position, playing: input.playing },
    input.fallbacks
  );
  return {
    label: input.label,
    song: input.song ?? null,
    duration: encodeNumber(input.duration),
    position: encodeNumber(input.position),
    playing: input.playing,
    fallbacks: input.fallbacks,
    calls: calls.splice(0)
  };
});

// Event wiring mirroring App.tsx:782-878: only play, pause, seeked, durationchange call updateSystemMedia.
const player = Object.assign(new EventTarget(), {
  duration: NaN,
  currentTime: 0,
  paused: true
});
let currentSongData: Any = {};
const updateMediaSessionMetaData = () => {
  updateSystemMedia(
    currentSongData,
    { duration: player.duration, position: player.currentTime, playing: !player.paused },
    fallbacksEn
  );
};
player.addEventListener('play', updateMediaSessionMetaData);
player.addEventListener('pause', updateMediaSessionMetaData);
player.addEventListener('seeked', updateMediaSessionMetaData);
player.addEventListener('durationchange', updateMediaSessionMetaData);

const eventScript: {
  op: string;
  song?: Any;
  duration?: number;
  position?: number;
  paused?: boolean;
  event?: string;
}[] = [
  { op: 'event', event: 'durationchange' },
  { op: 'state', song: { title: 'First', artists: [{ name: 'Band' }], album: { name: 'LP' }, artworkPath: 'http://nemora.localhost/1.png' }, duration: 210, position: 0, paused: true },
  { op: 'event', event: 'loadstart' },
  { op: 'event', event: 'durationchange' },
  { op: 'event', event: 'canplay' },
  { op: 'state', paused: false, position: 0.25 },
  { op: 'event', event: 'play' },
  { op: 'state', position: 42.5 },
  { op: 'event', event: 'timeupdate' },
  { op: 'state', position: 100 },
  { op: 'event', event: 'seeking' },
  { op: 'event', event: 'seeked' },
  { op: 'state', paused: true, position: 101.2 },
  { op: 'event', event: 'pause' },
  { op: 'event', event: 'error' },
  { op: 'state', song: {}, duration: 0, position: 0, paused: true },
  { op: 'event', event: 'pause' },
  { op: 'event', event: 'ended' }
];

const events = eventScript.map((step) => {
  calls.length = 0;
  if (step.op === 'state') {
    if (step.song !== undefined) currentSongData = step.song;
    if (step.duration !== undefined) player.duration = step.duration;
    if (step.position !== undefined) player.currentTime = step.position;
    if (step.paused !== undefined) player.paused = step.paused;
  } else if (step.op === 'event' && step.event) {
    player.dispatchEvent(new Event(step.event));
  }
  return {
    ...step,
    duration: step.duration !== undefined ? encodeNumber(step.duration) : undefined,
    calls: calls.splice(0)
  };
});

process.stdout.write(JSON.stringify({ direct, events }));
