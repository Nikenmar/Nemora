/*
 * Oracle: Discord Rich Presence activity formatting, event triggers and 3-second throttling
 * (`App.tsx:880-937`, `platform/api/player-controls.ts`, `platform/runtime/index.ts:288-290`, 3.0.5).
 * Regenerate with `tools/oracle/run.ps1 -Name discord -Old E:\NemoraReborn\apps\desktop`.
 */
import { playerControls } from './discord/api/player-controls';
import { calls, getRuntime } from './discord/runtime';

type Any = any;

// Virtual clock matching tools/oracle/playback/env.ts.
const EPOCH = 1_700_000_000_000;
let nowMs = 1000;
let timers: { id: number; at: number; run: () => void }[] = [];
let lastTimer = 0;

Date.now = () => EPOCH + nowMs;
globalThis.setTimeout = ((run: () => void, delay = 0) => {
  timers.push({ id: (lastTimer += 1), at: nowMs + delay, run });
  return lastTimer;
}) as never;
globalThis.clearTimeout = ((id: number) => {
  timers = timers.filter((t) => t.id !== id);
}) as never;

const advanceTo = (until: number) => {
  for (;;) {
    const at = Math.min(...timers.map((t) => t.at));
    if (!(at <= until)) break;
    const idx = timers.findIndex((t) => t.at === at);
    const [timer] = timers.splice(idx, 1);
    nowMs = Math.max(nowMs, timer.at);
    timer.run();
  }
  nowMs = until;
};

const encodeNumber = (n: number): number | string =>
  Number.isNaN(n) ? 'NaN' : n === Infinity ? 'Infinity' : n === -Infinity ? '-Infinity' : n;

const labels: Record<string, string> = {
  'discordrpc.untitledSong': 'An untitled song',
  'discordrpc.unknownArtist': 'an unknown artist',
  'discordrpc.playingASong': 'Playing a song',
  'discordrpc.noraOnGitHub': 'Nemora on GitHub'
};
const t = (key: string) => labels[key] ?? key;

const player = Object.assign(new EventTarget(), {
  paused: true,
  currentTime: 0,
  duration: NaN
});
let currentSongData: Any = {};

// Exact logic of App.tsx:880-937.
const setDiscordRpcActivity = () => {
  if (currentSongData) {
    const truncateText = (text: string, maxLength: number) => {
      return text.length > maxLength ? `${text.slice(0, maxLength - 3)}...` : text;
    };
    const title = truncateText(currentSongData?.title ?? t('discordrpc.untitledSong'), 128);
    const artists = truncateText(
      `${currentSongData.artists?.map((artist: Any) => artist.name).join(', ') || t('discordrpc.unknownArtist')}`,
      128
    );

    const now = Date.now();
    const firstArtistWithArtwork = currentSongData?.artists?.find(
      (artist: Any) => artist.onlineArtworkPaths !== undefined
    );
    const onlineArtworkLink = firstArtistWithArtwork?.onlineArtworkPaths?.picture_small;
    playerControls.setDiscordRpcActivity({
      timestamps: {
        start: player.paused ? undefined : now - (player.currentTime ?? 0) * 1000,
        end: player.paused ? undefined : now + ((player.duration ?? 0) - (player.currentTime ?? 0)) * 1000
      },
      details: title,
      state: artists,
      assets: {
        large_image: 'nemora_logo',
        small_image: onlineArtworkLink ?? 'song_artwork',
        small_text: firstArtistWithArtwork ? firstArtistWithArtwork.name : t('discordrpc.playingASong')
      },
      buttons: [
        {
          label: t('discordrpc.noraOnGitHub'),
          url: 'https://github.com/Nikenmar/Nemora'
        }
      ]
    });
  }
};

player.addEventListener('play', setDiscordRpcActivity);
player.addEventListener('pause', setDiscordRpcActivity);
player.addEventListener('seeked', setDiscordRpcActivity);

type Step =
  | { op: 'enable'; enabled: boolean }
  | { op: 'state'; song?: Any; duration?: number; position?: number; paused?: boolean }
  | { op: 'event'; event: string }
  | { op: 'advance'; ms: number };

const steps: Step[] = [
  // Disabled at start: events produce nothing.
  { op: 'state', song: { title: 'Disabled Song', artists: [{ name: 'A' }] }, duration: 200, position: 10, paused: false },
  { op: 'event', event: 'play' },
  // Enable and fire events (including non-triggering durationchange / timeupdate / ended).
  { op: 'enable', enabled: true },
  { op: 'event', event: 'durationchange' },
  { op: 'event', event: 'timeupdate' },
  { op: 'event', event: 'ended' },
  // 1) Normal song with online artwork on second artist; sends immediately and starts 3000ms window.
  {
    op: 'state',
    song: {
      title: '春の夜',
      artists: [
        { name: 'Кино' },
        { name: '星野源', onlineArtworkPaths: { picture_small: 'https://example.org/small.jpg' } }
      ]
    },
    duration: 210.5,
    position: 12.3455,
    paused: false
  },
  { op: 'event', event: 'play' },
  // Within 3000ms window: queued, NOT sent immediately.
  { op: 'advance', ms: 500 },
  { op: 'state', position: 50.1234 },
  { op: 'event', event: 'seeked' },
  { op: 'advance', ms: 1000 },
  { op: 'state', paused: true, position: 55.6 },
  { op: 'event', event: 'pause' },
  // Just before 3000ms window expires (elapsed 2999ms): still queued.
  { op: 'advance', ms: 1499 },
  // Window expires (elapsed 3000ms): latest queued (paused state) fires.
  { op: 'advance', ms: 1 },
  // Immediately after window closes: next event sends immediately!
  { op: 'advance', ms: 1 },
  { op: 'state', song: {}, duration: NaN, position: 0, paused: true },
  { op: 'event', event: 'pause' },
  // Single event in a window: window closes cleanly with no second send.
  { op: 'advance', ms: 3000 },
  // Empty string title (?? keeps ""), empty artists array (|| uses unknownArtist), duration NaN while playing.
  { op: 'state', song: { title: '', artists: [] }, duration: NaN, position: 4.5, paused: false },
  { op: 'event', event: 'play' },
  { op: 'advance', ms: 3000 },
  // Single empty artist name -> fallback; duration 0 while playing.
  { op: 'state', song: { title: 'ZeroDur', artists: [{ name: '' }] }, duration: 0, position: 2.25, paused: false },
  { op: 'event', event: 'play' },
  { op: 'advance', ms: 3000 },
  // Two empty artist names -> ", " (truthy!), onlineArtworkPaths: null quirk (!== undefined is true!).
  { op: 'state', song: { title: 'NullArtPaths', artists: [{ name: '' }, { name: '', onlineArtworkPaths: null }] }, duration: 100, position: 10, paused: true },
  { op: 'event', event: 'pause' },
  { op: 'advance', ms: 3000 },
  // onlineArtworkPaths: {} (no picture_small -> 'song_artwork', small_text = artist name).
  { op: 'state', song: { title: 'EmptyArtObj', artists: [{ name: 'Solo', onlineArtworkPaths: {} }] }, duration: 100, position: 10, paused: true },
  { op: 'event', event: 'pause' },
  { op: 'advance', ms: 3000 },
  // onlineArtworkPaths: { picture_small: '' } (empty string kept by ??), artist without name.
  { op: 'state', song: { title: 'EmptyPicUrl', artists: [{ onlineArtworkPaths: { picture_small: '' } }] }, duration: 100, position: 10, paused: true },
  { op: 'event', event: 'pause' },
  { op: 'advance', ms: 3000 },
  // Truncation boundaries: exact 128 chars (not truncated) vs 129 chars (truncated to 125 + '...').
  { op: 'state', song: { title: 'A'.repeat(128), artists: [{ name: 'Б'.repeat(128) }] }, duration: 100, position: 0, paused: true },
  { op: 'event', event: 'pause' },
  { op: 'advance', ms: 3000 },
  { op: 'state', song: { title: 'A'.repeat(129), artists: [{ name: '曲'.repeat(129) }] }, duration: 100, position: 0, paused: true },
  { op: 'event', event: 'pause' },
  { op: 'advance', ms: 3000 },
  // Emoji (UTF-16 surrogate pair = length 2): 64 emojis = UTF-16 length 128 (not truncated), 65 emojis = 130 -> 62 emojis + '...'? Wait: 125 UTF-16 units splits 63rd emoji in JS, so test 124 ASCII + 2 emojis = 128 vs 125 ASCII + 2 emojis = 129 (clean split at 125!).
  { op: 'state', song: { title: 'x'.repeat(124) + '🎵🎵', artists: [{ name: 'y'.repeat(125) + '🎵🎵' }] }, duration: 100, position: 0, paused: true },
  { op: 'event', event: 'pause' },
  { op: 'advance', ms: 3000 },
  // Null currentSongData: ignored.
  { op: 'state', song: null, duration: 100, position: 0, paused: false },
  { op: 'event', event: 'play' },
  { op: 'advance', ms: 3000 },
  // Non-finite position while playing -> both timestamps undefined.
  { op: 'state', song: { title: 'NanPos', artists: [{ name: 'X' }] }, duration: 100, position: NaN, paused: false },
  { op: 'event', event: 'play' },
  { op: 'advance', ms: 3000 },
  // Large payload (500-char title, 50 artists).
  { op: 'state', song: { title: 'Я'.repeat(500), artists: Array.from({ length: 50 }, (_, i) => ({ name: `Art${i}` })) }, duration: 999.999, position: 123.4565, paused: false },
  { op: 'event', event: 'play' },
  // Quirk test: queue a second activity inside the 3000ms window, THEN disable Discord RPC.
  // runtime calls disconnect immediately; player-controls does not cancel its timer, so the queued activity still fires at +3000ms.
  { op: 'advance', ms: 1000 },
  { op: 'state', song: { title: 'BeforeDisable', artists: [{ name: 'Z' }] }, duration: 100, position: 5, paused: false },
  { op: 'event', event: 'seeked' },
  { op: 'enable', enabled: false },
  { op: 'event', event: 'pause' },
  { op: 'advance', ms: 2000 }
];

const results = steps.map((step) => {
  calls.length = 0;
  if (step.op === 'enable') {
    getRuntime().saveEnableDiscordRPC(step.enabled);
  } else if (step.op === 'state') {
    if ('song' in step) currentSongData = step.song;
    if (step.duration !== undefined) player.duration = step.duration;
    if (step.position !== undefined) player.currentTime = step.position;
    if (step.paused !== undefined) player.paused = step.paused;
  } else if (step.op === 'event') {
    player.dispatchEvent(new Event(step.event));
  } else if (step.op === 'advance') {
    advanceTo(nowMs + step.ms);
  }
  return {
    now: nowMs,
    wallClock: EPOCH + nowMs,
    step:
      step.op === 'state'
        ? {
            ...step,
            duration: step.duration !== undefined ? encodeNumber(step.duration) : undefined,
            position: step.position !== undefined ? encodeNumber(step.position) : undefined
          }
        : step,
    calls: calls.splice(0)
  };
});

process.stdout.write(JSON.stringify(results));
