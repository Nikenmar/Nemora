/*
 * Oracle: the notification the web view makes of a message of the core (3.0.5,
 * `other/parseNotificationFromMain.tsx`, copied unchanged) and the throttle each message code goes
 * through (`utils/throttle.ts`), for the Rust port (crates/nemora-app/tests/notifications_oracle.rs).
 * Regenerate with `tools/oracle/run.ps1 -Name notifications -Old E:\NemoraReborn\apps\desktop`.
 *
 * The parser's table keeps what its updates write into it (the first song's id stays the id of every
 * `PARSE_SUCCESSFUL`, a finished palette bar shortens the later ones), so the messages are one long
 * sequence: every code in three languages with full, empty and missing data, then random ones.
 *
 * The throttle runs on a clock of its own: at each step some time passes, then a call may come.
 */
import i18n from './notifications/i18n';
import parse from './notifications/other/parseNotificationFromMain';
import throttle from './notifications/utils/throttle';

// mulberry32: only generates the inputs.
const makePrng = (seed: number) => () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const prng = makePrng(20261218);
const int = (n: number) => Math.floor(prng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)];

const CODES = (
  'INFO SUCCESS FAILURE LOADING SONG_LIKE SONG_DISLIKE ARTIST_LIKE ARTIST_DISLIKE PROMPT_CLOSED_BEFORE_INPUT ' +
  'PARSE_FAILED PARSE_SUCCESSFUL SONG_DELETED NO_NETWORK_CONNECTION NETWORK_DISCONNECTED NETWORK_CONNECTED ' +
  'APP_THEME_CHANGE PLAYBACK_FROM_UNKNOWN_SOURCE AUDIO_PARSING_PROCESS_UPDATE ARTWORK_GENERATING_PROCESS_UPDATE ' +
  'SONG_PALETTE_GENERATING_PROCESS_UPDATE GENRE_PALETTE_GENERATING_PROCESS_UPDATE SONG_REMOVE_PROCESS_UPDATE ' +
  'NO_MORE_SONG_PALETTES NO_MORE_GENRE_PALETTES SONG_BLACKLISTED SONG_WHITELISTED FOLDER_BLACKLISTED ' +
  'FOLDER_WHITELISTED PENDING_METADATA_UPDATES_SAVED FOLDER_PARSED_FOR_DIRECTORIES RESET_SUCCESSFUL RESET_FAILED ' +
  'LYRICS_SAVE_QUEUED LYRICS_SAVED_IN_LRC_FILE PENDING_LYRICS_SAVED LYRICS_FIND_FAILED LYRICS_TRANSLATION_SUCCESS ' +
  'LYRICS_TRANSLATION_FAILED LYRICS_TRANSLATION_TO_SAME_SOURCE_LANGUAGE LYRICS_CONVERT_SUCCESS LYRICS_CONVERT_FAILED ' +
  'RESET_CONVERTED_LYRICS_SUCCESS RESET_CONVERTED_LYRICS_FAILED SONG_EXT_NOT_SUPPORTED_FOR_LYRICS_SAVES ' +
  'APPDATA_EXPORT_STARTED APPDATA_IMPORT_STARTED APPDATA_EXPORT_SUCCESS APPDATA_IMPORT_SUCCESS APPDATA_EXPORT_FAILED ' +
  'APPDATA_IMPORT_SUCCESS_WITH_PENDING_RESTART APPDATA_IMPORT_FAILED APPDATA_IMPORT_FAILED_DUE_TO_MISSING_FILES ' +
  'PLAYLIST_EXPORT_SUCCESS PLAYLIST_EXPORT_FAILED PLAYLIST_IMPORT_SUCCESS PLAYLIST_IMPORT_FAILED ' +
  'PLAYLIST_IMPORT_FAILED_DUE_TO_INVALID_FILE_DATA PLAYLIST_IMPORT_FAILED_DUE_TO_INVALID_FILE_EXTENSION ' +
  'PLAYLIST_IMPORT_FAILED_DUE_TO_SONGS_OUTSIDE_LIBRARY PLAYLIST_IMPORT_TO_EXISTING_PLAYLIST ' +
  'PLAYLIST_IMPORT_TO_EXISTING_PLAYLIST_FAILED PLAYLIST_CREATION_FAILED PLAYLIST_RENAME_SUCCESS PLAYLIST_NOT_FOUND ' +
  'SONG_REPARSE_SUCCESS SONG_REPARSE_FAILED ADDED_SONGS_TO_PLAYLIST ARTWORK_SAVED ARTWORK_SAVE_FAILED ' +
  'RESYNC_SUCCESSFUL RESYNC_PARTIAL METADATA_UPDATE_FAILED OPEN_SONG_IN_EXPLORER_FAILED DESTINATION_NOT_SELECTED ' +
  'MUSIC_FOLDER_DELETED EMPTY_MUSIC_FOLDER_DELETED WHITELISTING_FOLDER_FAILED_DUE_TO_BLACKLISTED_PARENT_FOLDER ' +
  'WHITELISTING_SONG_FAILED_DUE_TO_BLACKLISTED_DIRECTORY NOT_A_CODE'
).split(' ');

const full = () => ({
  name: pick(['Glow', 'Звезда', '残酷な天使のテーゼ', 'a $& b']),
  title: pick(['Glow', 'Любовь', '$t(common.cancel)']),
  count: pick([0, 1, 2, 5, 21, 1000]),
  folderCount: pick([0, 1, 3]),
  total: pick([0, 1, 7, 12.5]),
  value: pick([0, 1, 7, 12.5]),
  theme: pick(['dark', 'light']),
  ext: 'mp3',
  language: 'ja',
  message: 'it broke',
  folderName: 'Music',
  parentFolderName: 'D:\\',
  songName: 'Glow',
  directoryName: 'Music',
  songId: pick(['s1', 's2', 's3']),
  path: 'D:\\Music\\Glow.mp3',
  artworkPath: 'nemora://cover/1'
});
const some = () =>
  Object.fromEntries(Object.entries(full()).flatMap(([k, v]) => (prng() < 0.5 ? [] : [[k, prng() < 0.1 ? null : v]])));

const messages: unknown[] = [];
const say = async (language: string, code: string, data: Record<string, unknown> | null | undefined) => {
  if (i18n.language !== language) await i18n.changeLanguage(language);
  const { buttons, ...rest } = parse(code as never, data as never);
  messages.push({ language, code, data, notification: { ...rest, buttons: buttons?.map((b) => b.label) } });
};

const throttleCase = () => {
  const realSetTimeout = globalThis.setTimeout;
  let now = 0;
  const timers: { at: number; run: () => void }[] = [];
  globalThis.setTimeout = ((run: () => void, delay: number) => timers.push({ at: now + delay, run })) as never;
  let shown: string[] = [];
  const show = throttle((text?: string) => shown.push(String(text)), 300);
  const steps = [];
  for (let i = 0; i < 25; i += 1) {
    const wait = pick([0, 0, 10, 100, 150, 300, 301, 700]);
    const until = now + wait;
    shown = [];
    for (let due = timers.findIndex((t) => t.at <= until); due >= 0; due = timers.findIndex((t) => t.at <= until)) {
      const [timer] = timers.splice(due, 1);
      now = timer.at;
      timer.run();
    }
    now = until;
    const call = prng() < 0.7 ? `m${i}` : null;
    if (call) show(call);
    steps.push({ wait, call, shown });
  }
  globalThis.setTimeout = realSetTimeout;
  return steps;
};

const main = async () => {
  for (const language of ['ru', 'en', 'ja'])
    for (const code of CODES) {
      await say(language, code, full());
      await say(language, code, {});
      await say(language, code, undefined);
    }
  for (let i = 0; i < 500; i += 1) await say(pick(['ru', 'en', 'ja']), pick(CODES), prng() < 0.05 ? null : some());
  const throttles = Array.from({ length: 60 }, throttleCase);
  process.stdout.write(JSON.stringify({ messages, throttles }));
};
void main();
