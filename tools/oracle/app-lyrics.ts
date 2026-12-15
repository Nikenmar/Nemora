/*
 * Oracle: runs the 3.0.5 app-layer lyrics modules (copied into tools/oracle/app-lyrics/src/,
 * corrected where a comment says NATIVE) against deterministic stubs for IPC, filesystem,
 * and fetch, printing every input, recorded side effect, cache state, and output
 * as JSON for crates/nemora-app/tests/app_lyrics_oracle.rs.
 *
 * Regenerate from the worktree root:
 *   tools/oracle/run.ps1 -Name app-lyrics -Old E:\NemoraReborn\apps\desktop
 *
 * No live network, no user profile, and no real song lyrics are ever used.
 */
import getSongLyrics, {
  getCachedLyrics,
  toLrc,
  updateCachedLyrics
} from './app-lyrics/src/platform/core/lyrics/getSongLyrics';
import resetLyrics from './app-lyrics/src/platform/core/lyrics/resetLyrics';
import saveLyricsToLRCFile, {
  getLrcLyricLinesFromParsedLyrics,
  getLrcLyricsMetadata
} from './app-lyrics/src/platform/core/lyrics/saveLyricsToLrcFile';
import {
  basename,
  dirname,
  extname,
  join as pathJoin,
  removeDefaultAppProtocolFromFilePath
} from './app-lyrics/src/platform/core/lyrics/pathUtils';
import getTranslatedLyrics from './app-lyrics/src/platform/core/lyrics/getTranslatedLyrics';
import convertLyricsToPinyin from './app-lyrics/src/platform/core/lyrics/convertToPinyin';
import convertLyricsToRomaja from './app-lyrics/src/platform/core/lyrics/convertToRomaja';
import type { LyricsRepository } from './app-lyrics/src/platform/core/lyrics/repository';
import parseLyrics from './app-lyrics/src/common/parseLyrics';
import { recordedIpcCalls, setIpcHandler } from './app-lyrics/ipcStub';
import { resetWrittenFiles, writtenFiles } from './app-lyrics/fsStub';

type RecordedMessage = {
  messageCode: string;
  data?: unknown;
};

type RecordedRequest = {
  method: string;
  url: string;
  headers: [string, string][];
  body: string | null;
};

type SavedHttp = {
  status: number;
  statusText: string;
  body: string;
};

const makeRepo = (
  opts: {
    customLrcFilesSaveLocation?: string;
    throwOnMessageCode?: string;
  } = {}
) => {
  const messages: RecordedMessage[] = [];
  const dataUpdates: { dataType: string; data?: string[] }[] = [];
  let threwOnce = false;
  const repo: LyricsRepository = {
    getUserData: () =>
      ({
        customLrcFilesSaveLocation: opts.customLrcFilesSaveLocation
      }) as UserData,
    readEmbeddedLyrics: async () => {
      throw new Error('readEmbeddedLyrics unused in 3.0.5');
    },
    writeEmbeddedLyrics: async () => {
      throw new Error('writeEmbeddedLyrics unused in 3.0.5');
    },
    decrypt: async () => {
      throw new Error('decrypt unused in 3.0.5');
    },
    searchUnsyncedLyrics: async () => {
      throw new Error('searchUnsyncedLyrics unused in 3.0.5');
    },
    sendMessage: (message) => {
      if (opts.throwOnMessageCode && !threwOnce && message.messageCode === opts.throwOnMessageCode) {
        threwOnce = true;
        throw new Error(`injected sendMessage failure on ${message.messageCode}`);
      }
      messages.push({
        messageCode: String(message.messageCode),
        ...(message.data !== undefined ? { data: message.data } : {})
      });
    },
    emitDataUpdate: (dataType, data) => {
      dataUpdates.push({ dataType: String(dataType), ...(data !== undefined ? { data } : {}) });
    }
  };
  return { repo, messages, dataUpdates };
};

const setNavigator = (online: boolean, platform = 'Win32') => {
  Object.defineProperty(globalThis, 'navigator', {
    value: { onLine: online, platform },
    configurable: true,
    writable: true
  });
};

// JSON cannot represent Infinity; clone SongLyrics converting Infinity to null
// (matching crates/nemora-core/tests/lyrics_oracle.rs).
const snapshot = <T>(val: T): unknown => {
  if (val === undefined) return null;
  return JSON.parse(JSON.stringify(val));
};

const clearCache = async () => {
  setNavigator(false);
  setIpcHandler(() => null);
  await getSongLyrics({ songTitle: '_clear', songPath: '_clear', duration: 0 }, 'ANY', 'OFFLINE_ONLY');
};

const normalizeHeaders = (init?: RequestInit): [string, string][] => {
  if (!init?.headers) return [];
  if (init.headers instanceof Headers) return [...init.headers.entries()];
  if (Array.isArray(init.headers)) return init.headers.map(([k, v]) => [String(k), String(v)]);
  return Object.entries(init.headers).map(([k, v]) => [String(k), String(v)]);
};

const withStubbedFetch = async <T>(
  saved: SavedHttp | { transportError: string },
  fn: () => Promise<T>
): Promise<{ requests: RecordedRequest[]; value: T }> => {
  const requests: RecordedRequest[] = [];
  const prevFetch = globalThis.fetch;
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
    const method = (init?.method ?? 'GET').toUpperCase();
    const headers = normalizeHeaders(init);
    const body = init?.body == null ? null : String(init.body);
    requests.push({ method, url, headers, body });
    if ('transportError' in saved) {
      throw new Error(saved.transportError);
    }
    const ok = saved.status >= 200 && saved.status < 300;
    return {
      ok,
      status: saved.status,
      statusText: saved.statusText,
      text: async () => saved.body,
      json: async () => JSON.parse(saved.body)
    } as unknown as Response;
  }) as typeof fetch;

  try {
    const value = await fn();
    return { requests, value };
  } finally {
    globalThis.fetch = prevFetch;
  }
};

// ============================================================================
// 1. pathUtils cases
// ============================================================================
function runPathUtilsCases() {
  const pathInputs = [
    '',
    '.',
    '/',
    '\\',
    'C:',
    'C:\\',
    'C:/',
    'C:\\Music\\song.mp3',
    'C:/Music/Album/01 Track.flac',
    'C:\\Music\\Album\\song.mp3.mp3',
    'C:\\Music\\noext',
    'C:\\Music\\.mp3',
    'C:\\Music\\folder\\',
    'C:\\Music\\folder///',
    '\\\\server\\share',
    '\\\\server\\share\\',
    '\\\\server\\share\\dir\\track.wav',
    '//server/share/dir/track.ogg',
    'relative/path/track.opus',
    'justfile.m4a',
    '.hidden',
    'trailing.dot.',
    'C:\\Музыка\\Звезда\\01 Песня.flac',
    'D:\\音楽\\東京\\夜の歌.mp3',
    '/single'
  ];

  const primitives = pathInputs.map((input) => ({
    input,
    basename: basename(input),
    dirname: dirname(input),
    extname: extname(input)
  }));

  const joinCases = [
    ['C:\\Music', 'song.lrc'],
    ['C:\\Music\\', 'song.lrc'],
    ['C:/Music///', 'song.lrc'],
    ['C:\\', 'song.lrc'],
    ['', 'song.lrc'],
    ['\\\\server\\share\\', 'track.lrc'],
    ['.', 'a.lrc'],
    ['D:\\Музыка\\', 'песня.lrc']
  ].map(([left, right]) => ({ left, right, output: pathJoin(left, right) }));

  const protocolInputs = [
    '',
    'C:\\Music\\song.mp3',
    'nora://localfiles/C:/Music/song.mp3',
    'nora://localfiles/C:/Music/song.mp3?ts=12345',
    'nora://localfiles/C:/Music/song.mp3?ts=12345&v=2',
    'nora:/localfiles/home/user/song.flac?cache=1',
    'nora:\\\\localfiles\\\\C:\\Music\\song.mp3',
    'nora:\\localfiles\\C:\\Music\\song.mp3?a=1&b=2',
    'nemora://localfiles/C:/Music/song.mp3?ts=99',
    'C:\\Music\\song.mp3?ts=12345',
    'C:\\Music\\song.mp3?bad query',
    'nora://localfiles/D:/音楽/夜の歌.mp3?t=42'
  ];

  setNavigator(true, 'Win32');
  const stripWin32 = protocolInputs.map((input) => ({
    input,
    isLinux: false,
    output: removeDefaultAppProtocolFromFilePath(input)
  }));

  setNavigator(true, 'Linux x86_64');
  const stripLinux = protocolInputs.map((input) => ({
    input,
    isLinux: true,
    output: removeDefaultAppProtocolFromFilePath(input)
  }));

  setNavigator(true, 'Win32');
  return { primitives, joinCases, stripWin32, stripLinux };
}

// ============================================================================
// 2. saveLyricsToLrcFile & toLrc cases
// ============================================================================
async function runLrcCases() {
  const sampleSongLyrics: { name: string; songPath: string; customDir?: string; songLyrics: SongLyrics }[] = [
    {
      name: 'synced_full_metadata',
      songPath: 'C:\\Music\\Artist\\01 Morning Light.flac',
      songLyrics: {
        title: 'Fallback Title',
        source: 'IN_SONG_LYRICS',
        lyricsType: 'SYNCED',
        isOfflineLyricsAvailable: true,
        lyrics: parseLyrics(
          '[ti:Morning Light]\n[ar:Aoi Trio]\n[al:First Light]\n[lang:en]\n[length:03:25]\n[offset:+250]\n[copyright:Synthetic Test]\n[00:01.00]First line\n[00:05.50]Second line\n[01:02.05]\n[10:09.99]Ten minutes in'
        )
      }
    },
    {
      name: 'synced_with_translations_and_custom_dir',
      songPath: 'C:\\Music\\Album\\track.mp3',
      customDir: 'D:\\LyricsOut\\',
      songLyrics: {
        title: 'Starlight',
        source: 'LRCLIB',
        lyricsType: 'SYNCED',
        isOfflineLyricsAvailable: true,
        lyrics: parseLyrics(
          '[ti:Starlight]\n[ar:Synth Band]\n[00:00.00]光の中へ\n[00:00.00][lang:en]Into the light\n[00:00.00][lang:ru]В свет\n[00:04.25]風に吹かれて\n[00:04.25][lang:en]Blown by the wind'
        )
      }
    },
    {
      name: 'enhanced_synced',
      songPath: 'C:\\Music\\song.mp3.mp3',
      songLyrics: {
        title: 'Word Timed',
        source: 'IN_SONG_LYRICS',
        lyricsType: 'ENHANCED_SYNCED',
        isOfflineLyricsAvailable: true,
        lyrics: parseLyrics(
          '[00:01.00]<00:01.00> hello <00:01.50> bright <00:02.05> world\n[00:03.00]<00:03.00> next <00:03.75> line'
        )
      }
    },
    {
      name: 'unsynced_plain_with_fallback_meta',
      songPath: 'C:\\Music\\noext',
      songLyrics: {
        title: 'Plain Song',
        source: 'LRCLIB',
        lyricsType: 'UN_SYNCED',
        isOfflineLyricsAvailable: true,
        lyrics: {
          ...parseLyrics('First plain line\nSecond plain line\n[lang:es]Segunda linea'),
          originalLanguage: 'en',
          offset: 0.5,
          copyright: 'Manual Copyright'
        }
      }
    },
    {
      name: 'unsynced_zero_offset_and_dotfile',
      songPath: 'C:\\Music\\.mp3',
      songLyrics: {
        title: 'Dotfile Track',
        source: 'IN_SONG_LYRICS',
        lyricsType: 'UN_SYNCED',
        isOfflineLyricsAvailable: true,
        lyrics: {
          ...parseLyrics('Only one line'),
          offset: undefined
        }
      }
    },
    {
      name: 'unicode_path_and_cyrillic_japanese',
      songPath: 'D:\\Музыка\\東京\\01 Ночь.opus',
      songLyrics: {
        title: 'Ночь в Токио',
        source: 'IN_SONG_LYRICS',
        lyricsType: 'SYNCED',
        isOfflineLyricsAvailable: true,
        lyrics: parseLyrics('[ar:Кино Тест]\n[00:02.345]Тихая ночь\n[00:12.999]静かな夜')
      }
    },
    {
      name: 'unsynced_with_enhanced_word_array',
      songPath: 'C:\\Music\\hybrid.flac',
      songLyrics: {
        title: 'Hybrid',
        source: 'IN_SONG_LYRICS',
        lyricsType: 'UN_SYNCED',
        isOfflineLyricsAvailable: true,
        lyrics: {
          isSynced: false,
          isRomanized: false,
          isTranslated: false,
          isReset: false,
          unparsedLyrics: '',
          offset: 0,
          translatedLanguages: [],
          parsedLyrics: [
            {
              originalText: [
                { text: 'word1', unparsedText: '<00:01.00> word1', start: 1, end: 2 },
                { text: 'word2', unparsedText: '<00:02.00> word2', start: 2, end: 3 }
              ],
              translatedTexts: [],
              isEnhancedSynced: true,
              start: 1,
              end: 3
            },
            {
              originalText: '',
              translatedTexts: [],
              isEnhancedSynced: false,
              start: 5,
              end: 10
            }
          ]
        }
      }
    }
  ];

  const cases = [];
  for (const item of sampleSongLyrics) {
    resetWrittenFiles();
    const { repo } = makeRepo({ customLrcFilesSaveLocation: item.customDir });
    const meta = getLrcLyricsMetadata(item.songLyrics);
    const lrcLines = getLrcLyricLinesFromParsedLyrics(item.songLyrics.lyrics.parsedLyrics, item.songLyrics.lyrics.isSynced);
    const toLrcText = toLrc(item.songLyrics);
    await saveLyricsToLRCFile(repo, item.songPath, item.songLyrics);
    cases.push({
      name: item.name,
      songPath: item.songPath,
      customDir: item.customDir ?? null,
      songLyrics: snapshot(item.songLyrics),
      metadata: snapshot(meta),
      lrcLines,
      toLrc: toLrcText,
      written: [...writtenFiles]
    });
  }
  return cases;
}

// ============================================================================
// 3. getSongLyrics + cache + resetLyrics cases
// ============================================================================
async function runGetAndResetCases() {
  const track: LyricsRequestTrackInfo = {
    songTitle: 'Synthetic Track',
    songArtists: ['Test Artist'],
    album: 'Test Album',
    songPath: 'C:\\Music\\synthetic.flac',
    duration: 205
  };

  const SYNCED_TEXT = '[ti:Synthetic Track]\n[ar:Test Artist]\n[00:01.00]Line one\n[00:03.00]Line two';
  const ENHANCED_TEXT = '[00:01.00]<00:01.00> One <00:01.50> two\n[00:03.00]<00:03.00> Three';
  const UNSYNCED_TEXT = 'Plain line one\nPlain line two';

  type Step = {
    name: string;
    online: boolean;
    lyricsType?: LyricsTypes;
    requestType?: LyricsRequestTypes;
    stored: { text: string; source: string; synced: boolean } | null;
  };

  const steps: Step[] = [
    {
      name: 'stored_tags_any',
      online: true,
      lyricsType: 'ANY',
      requestType: 'ANY',
      stored: { text: SYNCED_TEXT, source: 'tags', synced: true }
    },
    {
      name: 'stored_lrc_file_offline',
      online: false,
      lyricsType: 'ANY',
      requestType: 'ANY',
      stored: { text: SYNCED_TEXT, source: 'lrc_file', synced: true }
    },
    {
      name: 'stored_user_offline_only',
      online: true,
      lyricsType: 'ANY',
      requestType: 'OFFLINE_ONLY',
      stored: { text: UNSYNCED_TEXT, source: 'user', synced: false }
    },
    {
      name: 'stored_lrclib_online_only',
      online: true,
      lyricsType: 'SYNCED',
      requestType: 'ONLINE_ONLY',
      stored: { text: SYNCED_TEXT, source: 'lrclib', synced: true }
    },
    {
      name: 'stored_musixmatch_enhanced_accepted_as_synced',
      online: true,
      lyricsType: 'SYNCED',
      requestType: 'ANY',
      stored: { text: ENHANCED_TEXT, source: 'musixmatch', synced: true }
    },
    {
      name: 'stored_custom_source_enhanced_exact',
      online: true,
      lyricsType: 'ENHANCED_SYNCED',
      requestType: 'ANY',
      stored: { text: ENHANCED_TEXT, source: 'custom_provider', synced: true }
    },
    {
      name: 'reject_unsynced_when_synced_wanted_preserves_cache',
      online: true,
      lyricsType: 'SYNCED',
      requestType: 'ANY',
      stored: { text: UNSYNCED_TEXT, source: 'lrclib', synced: false }
    },
    {
      name: 'reject_synced_when_enhanced_wanted_preserves_cache',
      online: true,
      lyricsType: 'ENHANCED_SYNCED',
      requestType: 'ANY',
      stored: { text: SYNCED_TEXT, source: 'lrclib', synced: true }
    },
    {
      name: 'reject_synced_when_unsynced_wanted_preserves_cache',
      online: true,
      lyricsType: 'UN_SYNCED',
      requestType: 'ANY',
      stored: { text: SYNCED_TEXT, source: 'lrclib', synced: true }
    },
    {
      name: 'accept_unsynced_when_unsynced_wanted',
      online: false,
      lyricsType: 'UN_SYNCED',
      requestType: 'ONLINE_ONLY',
      stored: { text: UNSYNCED_TEXT, source: 'user', synced: false }
    },
    {
      name: 'stored_null_clears_cache',
      online: true,
      lyricsType: 'ANY',
      requestType: 'ANY',
      stored: null
    }
  ];

  await clearCache();
  const getSteps = [];
  for (const step of steps) {
    setNavigator(step.online);
    setIpcHandler(() => step.stored);
    const result = await getSongLyrics(track, step.lyricsType, step.requestType);
    getSteps.push({
      name: step.name,
      online: step.online,
      lyricsType: step.lyricsType ?? 'ANY',
      requestType: step.requestType ?? 'ANY',
      stored: step.stored,
      ipcCalls: [...recordedIpcCalls],
      result: snapshot(result),
      cachedAfter: snapshot(getCachedLyrics())
    });
  }

  // updateCachedLyrics keeps cache when callback returns undefined
  setNavigator(true);
  setIpcHandler(() => ({ text: SYNCED_TEXT, source: 'lrclib', synced: true }));
  await getSongLyrics(track);
  await updateCachedLyrics(() => undefined);
  const cacheAfterUndefinedUpdate = snapshot(getCachedLyrics());

  // resetLyrics cases
  // a) Empty cache
  await clearCache();
  const emptyResetRepo = makeRepo();
  const resetEmpty = await resetLyrics(emptyResetRepo.repo);

  // b) Populated translated + romanized synced lyrics
  setNavigator(true);
  setIpcHandler(() => ({
    text: '[00:01.00]光の中へ\n[00:01.00][lang:en]Into the light\n[00:03.00]風に吹かれて',
    source: 'lrclib',
    synced: true
  }));
  await getSongLyrics(track);
  await updateCachedLyrics((prev) => {
    if (!prev) return undefined;
    prev.lyrics.isRomanized = true;
    prev.lyrics.parsedLyrics[0].romanizedText = 'hikari no naka he';
    prev.lyrics.parsedLyrics[1].romanizedText = 'kaze ni fuka re te';
    return prev;
  });
  const okResetRepo = makeRepo();
  const resetOk = await resetLyrics(okResetRepo.repo);

  // c) Error during resetLyrics (sendMessage throws)
  const failResetRepo = makeRepo({ throwOnMessageCode: 'RESET_CONVERTED_LYRICS_SUCCESS' });
  const resetFail = await resetLyrics(failResetRepo.repo);

  return {
    track,
    getSteps,
    cacheAfterUndefinedUpdate,
    resetCases: [
      {
        name: 'empty_cache',
        result: snapshot(resetEmpty),
        messages: emptyResetRepo.messages,
        cachedAfter: snapshot(getCachedLyrics())
      },
      {
        name: 'populated_synced_translated_romanized',
        result: snapshot(resetOk),
        messages: okResetRepo.messages,
        cachedAfter: snapshot(getCachedLyrics())
      },
      {
        name: 'send_message_error',
        result: snapshot(resetFail),
        messages: failResetRepo.messages,
        cachedAfter: snapshot(getCachedLyrics())
      }
    ]
  };
}

// ============================================================================
// 4. getTranslatedLyrics cases
// ============================================================================
async function runTranslateCases() {
  const track: LyricsRequestTrackInfo = {
    songTitle: 'Translate Track',
    songPath: 'C:\\Music\\translate.flac',
    duration: 180
  };

  type TranslateCase = {
    name: string;
    initialStored: { text: string; source: string; synced: boolean } | null;
    preRomanized?: string[];
    languageCode: string;
    response: SavedHttp | { transportError: string };
  };

  const specs: TranslateCase[] = [
    {
      name: 'empty_cache',
      initialStored: null,
      languageCode: 'en',
      response: { status: 200, statusText: 'OK', body: '{}' }
    },
    {
      name: 'synced_ja_to_en_with_metadata_and_copyright',
      initialStored: {
        text: '[ti:Night Walk]\n[ar:Synth Trio]\n[al:Moon Album]\n[lang:ja]\n[length:03:00]\n[offset:+250]\n[copyright:Lyrics by LRCLIB (https://lrclib.net)]\n[00:01.00]光の中へ\n[00:03.50]♪\n[00:05.00]Hello\n[00:07.00]風に吹かれて',
        source: 'lrclib',
        synced: true
      },
      languageCode: 'en',
      response: {
        status: 200,
        statusText: 'OK',
        body: JSON.stringify({
          src: 'ja',
          sentences: [
            { trans: 'Into the light\n', orig: '光の中へ\n' },
            { trans: '♪\n', orig: '♪\n' },
            { trans: 'Hello\n', orig: 'Hello\n' },
            { trans: 'Blown by\nthe wind', orig: '風に吹かれて' },
            { src_translit: 'trailing metadata without trans' }
          ]
        })
      }
    },
    {
      name: 'unsynced_stays_without_times',
      initialStored: {
        text: '[offset:-300]\nFirst plain line [x2]\nSecond plain line',
        source: 'user',
        synced: false
      },
      languageCode: 'zh-CN',
      response: {
        status: 200,
        statusText: 'OK',
        body: JSON.stringify({ src: 'en', sentences: [{ trans: '第一行 [x2]\n' }, { trans: '第二行' }] })
      }
    },
    {
      name: 'synced_into_a_language_with_a_region',
      initialStored: { text: '[00:01.00]First line\n[00:03.00]Second line', source: 'user', synced: true },
      languageCode: 'zh-CN',
      response: {
        status: 200,
        statusText: 'OK',
        body: JSON.stringify({ src: 'en', sentences: [{ trans: '第一行\n' }, { trans: '第二行' }] })
      }
    },
    {
      name: 'synced_preserves_romanized_and_existing_copyright_suffix',
      initialStored: {
        text: '[ti:Already Translated]\n[copyright:Base. Lyrics translated using Google Translate.]\n[00:01.00]星が光る\n[00:04.00]風が吹く',
        source: 'lrclib',
        synced: true
      },
      preRomanized: ['hoshi ga hikaru', 'kaze ga fuku'],
      languageCode: 'ru',
      response: {
        status: 200,
        statusText: 'OK',
        body: JSON.stringify({
          src: 'ja',
          sentences: [
            { trans: 'Звезда сияет\n' },
            { trans: 'Ветер дует' }
          ]
        })
      }
    },
    {
      name: 'empty_language_code_defaults_auto_and_en',
      initialStored: {
        text: '[00:01.00]Привет мир\n[00:03.00]Тихая ночь',
        source: 'user',
        synced: true
      },
      languageCode: '',
      response: {
        status: 200,
        statusText: 'OK',
        body: JSON.stringify({
          src: 'ru',
          sentences: [{ trans: 'Hello world\n' }, { trans: 'Quiet night' }]
        })
      }
    },
    {
      name: 'same_source_language_single_sentence_split',
      initialStored: {
        text: '[00:01.00]First line\n[00:03.00]Second line',
        source: 'user',
        synced: true
      },
      languageCode: 'en',
      response: {
        status: 200,
        statusText: 'OK',
        body: JSON.stringify({
          src: 'en',
          sentences: [{ trans: 'First line translated\nSecond line translated' }]
        })
      }
    },
    {
      name: 'same_source_language_multi_sentence',
      initialStored: {
        text: '[00:01.00]Line A\n[00:03.00]Line B',
        source: 'user',
        synced: true
      },
      languageCode: 'en',
      response: {
        status: 200,
        statusText: 'OK',
        body: JSON.stringify({
          src: 'en',
          sentences: [{ trans: 'Line A alt' }, { trans: 'Line B alt' }]
        })
      }
    },
    {
      name: 'enhanced_synced_translation',
      initialStored: {
        text: '[00:01.00]<00:01.00> 風 <00:01.50> が吹く\n[00:03.00]<00:03.00> 星 <00:03.50> が光る',
        source: 'lrclib',
        synced: true
      },
      languageCode: 'en',
      response: {
        status: 200,
        statusText: 'OK',
        body: JSON.stringify({
          src: 'ja',
          sentences: [{ trans: 'The wind blows' }, { trans: 'The stars shine' }]
        })
      }
    },
    {
      name: 'unsynced_lyrics_translation_quirk',
      initialStored: {
        text: '光の中へ\n風に吹かれて',
        source: 'user',
        synced: false
      },
      languageCode: 'en',
      response: {
        status: 200,
        statusText: 'OK',
        body: JSON.stringify({
          src: 'ja',
          sentences: [{ trans: 'Into the light' }, { trans: 'Blown by the wind' }]
        })
      }
    },
    {
      name: 'http_500_failure',
      initialStored: {
        text: '[00:01.00]Test line',
        source: 'user',
        synced: true
      },
      languageCode: 'en',
      response: { status: 500, statusText: 'Internal Server Error', body: 'oops' }
    },
    {
      name: 'invalid_json_failure',
      initialStored: {
        text: '[00:01.00]Test line',
        source: 'user',
        synced: true
      },
      languageCode: 'en',
      response: { status: 200, statusText: 'OK', body: 'not json' }
    },
    {
      name: 'missing_sentences_failure',
      initialStored: {
        text: '[00:01.00]Test line',
        source: 'user',
        synced: true
      },
      languageCode: 'en',
      response: { status: 200, statusText: 'OK', body: '{"src":"ja"}' }
    }
  ];

  const out = [];
  for (const spec of specs) {
    await clearCache();
    if (spec.initialStored) {
      setNavigator(true);
      setIpcHandler(() => spec.initialStored);
      await getSongLyrics(track);
      if (spec.preRomanized) {
        await updateCachedLyrics((prev) => {
          if (!prev) return undefined;
          prev.lyrics.isRomanized = true;
          prev.lyrics.parsedLyrics.forEach((l, idx) => {
            l.romanizedText = spec.preRomanized![idx];
          });
          return prev;
        });
      }
    }
    const { repo, messages } = makeRepo();
    const { requests, value } = await withStubbedFetch(spec.response, () =>
      getTranslatedLyrics(repo, spec.languageCode)
    );
    out.push({
      name: spec.name,
      initialStored: spec.initialStored,
      preRomanized: spec.preRomanized ?? null,
      languageCode: spec.languageCode,
      response: spec.response,
      requests,
      messages,
      result: snapshot(value),
      cachedAfter: snapshot(getCachedLyrics())
    });
  }
  return out;
}

// ============================================================================
// 5. End-to-end convertLyricsToRomaja & convertLyricsToPinyin workflow cases
// ============================================================================
async function runConvertWorkflowCases() {
  const track: LyricsRequestTrackInfo = {
    songTitle: 'Convert Track',
    songPath: 'C:\\Music\\convert.flac',
    duration: 180
  };

  const runRomajaCase = async (
    name: string,
    stored: { text: string; source: string; synced: boolean } | null
  ) => {
    await clearCache();
    if (stored) {
      setNavigator(true);
      setIpcHandler(() => stored);
      await getSongLyrics(track);
    }
    const { repo, messages } = makeRepo();
    const result = await convertLyricsToRomaja(repo);
    return { name, stored, messages, result: snapshot(result), cachedAfter: snapshot(getCachedLyrics()) };
  };

  const runPinyinCase = async (
    name: string,
    stored: { text: string; source: string; synced: boolean } | null
  ) => {
    await clearCache();
    if (stored) {
      setNavigator(true);
      setIpcHandler(() => stored);
      await getSongLyrics(track);
    }
    const { repo, messages } = makeRepo();
    const result = await convertLyricsToPinyin(repo);
    return { name, stored, messages, result: snapshot(result), cachedAfter: snapshot(getCachedLyrics()) };
  };

  const romajaWorkflow = [
    await runRomajaCase('empty_cache', null),
    await runRomajaCase('synced_mixed_and_non_korean', {
      text: '[00:01.00]안녕하세요 여러분\n[00:03.00]Hello world\n[00:05.00]♪\n[00:07.00]오늘 밤 Dance with me',
      source: 'lrclib',
      synced: true
    }),
    await runRomajaCase('enhanced_synced_mixed_and_none', {
      text: '[00:01.00]<00:01.00> 빛 <00:01.50> into <00:02.00> 속으로\n[00:04.00]<00:04.00> only <00:04.50> english',
      source: 'lrclib',
      synced: true
    }),
    await runRomajaCase('compat_jamo_error_triggers_failed_message', {
      text: '[00:01.00]ㅋㅋㅋ 웃겨',
      source: 'user',
      synced: true
    })
  ];

  const pinyinWorkflow = [
    await runPinyinCase('empty_cache', null),
    await runPinyinCase('synced_mixed_and_non_chinese', {
      text: '[00:01.00]我喜欢听音乐，非常快乐。\n[00:03.00]Only English\n[00:05.00]♪\n[00:07.00]Baby 别离开 , 陪我 !',
      source: 'lrclib',
      synced: true
    }),
    await runPinyinCase('enhanced_synced_mixed_and_none', {
      text: '[00:01.00]<00:01.00> 星光 <00:01.50> shine <00:02.00> 夜空\n[00:04.00]<00:04.00> pure <00:04.50> ascii',
      source: 'lrclib',
      synced: true
    }),
    await runPinyinCase('unsynced_traditional', {
      text: '風雨過後總會看見彩虹\n時間流逝',
      source: 'user',
      synced: false
    })
  ];

  return { romajaWorkflow, pinyinWorkflow };
}

// ============================================================================
// 6. parseLyrics CJK language detection cases (exact 3.0.5 behavior)
// ============================================================================
function runLanguageDetectionCases() {
  const inputs = [
    '[00:01.00]光の中へ\n[00:02.00]風に吹かれて',
    '[00:01.00]東京大阪京都',
    '[00:01.00]アイウエオ カキクケコ',
    '[00:01.00]今天天气真好\n[00:02.00]微风轻轻吹过',
    '[00:01.00]風雨過後總會看見彩虹',
    '[00:01.00]오늘은 하늘이 맑고\n[00:02.00]바람이 시원합니다',
    '[00:01.00]Hello world\n[00:02.00]Plain English',
    '[lang:fr]\n[00:01.00]光の中へ',
    '[00:01.00]Hello こんにちは World',
    '[00:01.00]桜 駅 働 畑',
    '[00:01.00]中文和 ひらがな',
    '[00:01.00]가 나 다 라 a b',
    '光の中へ\n風に吹かれて',
    '光の中   ab\n風  吹かれ  ',
    '光の中ab\r\n風に',
    '光の中ab   \n風に',
    '光の中abcd\r\n風に',
    '光の中abcd\n風に',
    '光の中abc\r\n風に',
    '光の中abc\n風に',
    '光の中へ\n[en]Into the light\n風に吹かれて',
    '[en]光の中へ\n[en]Into the light',
    '오늘 a b c d e\r\n맑고'
  ];
  return inputs.map((input) => {
    const parsed = parseLyrics(input);
    return { input, originalLanguage: parsed.originalLanguage ?? null };
  });
}

async function main() {
  const pathUtils = runPathUtilsCases();
  const lrc = await runLrcCases();
  const getAndReset = await runGetAndResetCases();
  const translate = await runTranslateCases();
  const convertWorkflow = await runConvertWorkflowCases();
  const languageDetection = runLanguageDetectionCases();

  const payload = {
    generatedFrom: '3.0.6-stable (tools/oracle/app-lyrics/src)',
    pathUtils,
    lrc,
    getAndReset,
    translate,
    convertWorkflow,
    languageDetection
  };

  process.stdout.write(JSON.stringify(payload));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
