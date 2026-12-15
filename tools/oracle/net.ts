/*
 * Oracle: runs the web view's network modules and safeStorage (3.0.5, copied into
 * tools/oracle/net/ and corrected where a comment says NATIVE) against hand-made service responses in tools/oracle/net/responses/ and
 * prints every recorded request (method, URL, headers, body) and result as JSON, for the Rust
 * port (crates/nemora-app/tests/net_oracle.rs).
 *
 * Regenerate from the worktree root:
 *   $env:NODE_PATH = (Resolve-Path apps\desktop\node_modules).Path
 *   tools/oracle/run.ps1 -Name net -Old E:\NemoraReborn\apps\desktop
 *
 * No live network is ever touched: globalThis.fetch is stubbed and throws if any unexpected URL
 * is requested. All API keys and encryption secrets here are synthetic test values.
 */
import { scryptSync } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { default as stringSimilarity, ReturnTypeEnums } from 'didyoumean2';

import { setBuildEnvOverrideForTests } from './net/net/buildEnv';
import fetchSongArtworksFromSpotify from './net/net/fetchSongArtworksFromSpotify';
import fetchSongInfoFromLastFM from './net/net/fetchSongInfoFromLastFM';
import {
  fetchSongMetadataFromInternet,
  searchSongMetadataResultsInInternet
} from './net/net/fetchSongMetadataFromInternet';
import getArtistInfoFromNet from './net/net/getArtistInfoFromNet';
import hashText from './net/net/hashText';
import getAlbumInfoFromLastFM from './net/net/lastFm/getAlbumInfoFromLastFM';
import getArtistInfoFromLastFM from './net/net/lastFm/getArtistInfoFromLastFM';
import getSimilarTracks from './net/net/lastFm/getSimilarTracks';
import type { NetworkRepository } from './net/net/repository';
import { translateText } from './net/net/translateText';
import { isSongBlacklisted } from './net/blacklist/isBlacklisted';
import { normalize as normalizeWin32Path } from './net/playlists/pathUtils';
import {
  compare as safeCompare,
  decrypt as safeDecrypt,
  encrypt as safeEncrypt,
  setSecretKeyDeriverForTests
} from './net/secrets/safeStorage';

type SavedHttp = { status: number; statusText: string; body: string };
type SavedMap = Record<string, SavedHttp>;

const responsesDir = join(process.cwd(), 'tools', 'oracle', 'net', 'responses');
const loadResponses = (name: string): SavedMap =>
  JSON.parse(readFileSync(join(responsesDir, `${name}.json`), 'utf8')) as SavedMap;

const TRANSLATE_RES = loadResponses('translate');
const SPOTIFY_ART_RES = loadResponses('spotify_art');
const LASTFM_TRACK_RES = loadResponses('lastfm_track');
const LASTFM_ARTIST_RES = loadResponses('lastfm_artist');
const LASTFM_ALBUM_RES = loadResponses('lastfm_album');
const LASTFM_SIMILAR_RES = loadResponses('lastfm_similar');
const DEEZER_ARTIST_RES = loadResponses('deezer_artist');
const ITUNES_SEARCH_RES = loadResponses('itunes_search');
const DEEZER_SEARCH_RES = loadResponses('deezer_search');
const DEEZER_TRACK_RES = loadResponses('deezer_track');

type RecordedRequest = {
  method: string;
  url: string;
  headers: [string, string][];
  body: string | null;
};

const normalizeHeaders = (init?: RequestInit): [string, string][] => {
  if (!init?.headers) return [];
  if (init.headers instanceof Headers) {
    return [...init.headers.entries()];
  }
  if (Array.isArray(init.headers)) {
    return init.headers.map(([k, v]) => [String(k), String(v)]);
  }
  return Object.entries(init.headers).map(([k, v]) => [String(k), String(v)]);
};

const makeStubResponse = (saved: SavedHttp): Response => {
  const ok = saved.status >= 200 && saved.status < 300;
  return {
    ok,
    status: saved.status,
    statusText: saved.statusText,
    text: async () => saved.body,
    json: async () => JSON.parse(saved.body)
  } as unknown as Response;
};

const setOnline = (online: boolean) => {
  Object.defineProperty(globalThis, 'navigator', {
    value: { onLine: online },
    configurable: true,
    writable: true
  });
};

type FetchHandler = (req: RecordedRequest) => SavedHttp | { transportError: string };

const withStubbedFetch = async <T>(
  handler: FetchHandler,
  fn: () => Promise<T>
): Promise<{ requests: RecordedRequest[]; ok: true; value: T } | { requests: RecordedRequest[]; ok: false; errorName: string; errorMessage: string }> => {
  const requests: RecordedRequest[] = [];
  const prevFetch = globalThis.fetch;
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
    const method = (init?.method ?? 'GET').toUpperCase();
    const headers = normalizeHeaders(init);
    const body = init?.body == null ? null : String(init.body);
    const recorded: RecordedRequest = { method, url, headers, body };
    requests.push(recorded);
    const outcome = handler(recorded);
    if ('transportError' in outcome) {
      throw new Error(outcome.transportError);
    }
    return makeStubResponse(outcome);
  }) as typeof fetch;

  try {
    const value = await fn();
    return { requests, ok: true, value };
  } catch (error) {
    const err = error instanceof Error ? error : new Error(String(error));
    return { requests, ok: false, errorName: err.name, errorMessage: err.message };
  } finally {
    globalThis.fetch = prevFetch;
  }
};

// Keep a stable test repository snapshot matching the TypeScript NetworkRepository contract.
const SAMPLE_SONGS: SavableSongData[] = [
  {
    songId: 'song-gk',
    title: 'Группа крови',
    duration: 286,
    artists: [{ artistId: 'art-kino', name: 'Кино' }],
    album: { albumId: 'alb-gk', name: 'Группа крови' },
    year: 1988,
    paletteId: 'pal-gk',
    isAFavorite: true,
    isArtworkAvailable: true,
    path: 'D:\\Music\\Kino\\01 Группа крови.flac',
    addedDate: 1700000001000
  },
  {
    songId: 'song-voina',
    title: 'Война',
    duration: 244,
    artists: [{ artistId: 'art-kino', name: 'Кино' }],
    album: { albumId: 'alb-gk', name: 'Группа крови' },
    year: 1988,
    isAFavorite: false,
    isArtworkAvailable: false,
    path: 'D:\\Music\\Kino\\02 Война.flac',
    addedDate: 1700000002000
  },
  {
    songId: 'song-prohozhiy',
    title: 'Прохожий',
    duration: 218,
    artists: [
      { artistId: 'art-kino', name: 'Кино' },
      { artistId: 'art-tsoi', name: 'Виктор Цой' }
    ],
    album: { albumId: 'alb-other', name: 'Другой альбом' },
    isAFavorite: false,
    isArtworkAvailable: true,
    path: 'D:\\Music\\BlacklistedFolder\\sub\\Прохожий.mp3',
    addedDate: 1700000003000
  },
  {
    songId: 'song-poly',
    title: 'ポリリズム',
    duration: 250,
    artists: [{ artistId: 'art-perfume', name: 'Perfume' }],
    album: { albumId: 'alb-game', name: 'GAME' },
    year: 2008,
    isAFavorite: true,
    isArtworkAvailable: true,
    path: 'D:/Music/Perfume/Polyrhythm.flac',
    addedDate: 1700000004000
  },
  {
    songId: 'song-no-artists',
    title: 'Solo Instrumental',
    duration: 120,
    isAFavorite: false,
    isArtworkAvailable: false,
    path: 'D:\\Music\\Misc\\Solo.mp3',
    addedDate: 1700000005000
  }
];

const SAMPLE_ALBUMS: SavableAlbum[] = [
  {
    albumId: 'alb-gk',
    title: 'Группа крови',
    artists: [{ artistId: 'art-kino', name: 'Кино' }],
    songs: [
      { title: 'Группа крови', songId: 'song-gk' },
      { title: 'Война', songId: 'song-voina' }
    ],
    year: 1988,
    artworkName: 'alb-gk.webp'
  },
  {
    albumId: 'alb-game',
    title: 'GAME',
    artists: [
      { artistId: 'art-perfume', name: 'Perfume' },
      { artistId: 'art-nakata', name: 'Yasutaka Nakata' }
    ],
    songs: [{ title: 'ポリリズム', songId: 'song-poly' }],
    year: 2008
  },
  {
    albumId: 'alb-no-artists',
    title: 'No Artist Album',
    songs: []
  }
];

const SAMPLE_ARTISTS: SavableArtist[] = [
  {
    artistId: 'art-kino',
    name: 'Кино',
    songs: [{ title: 'Группа крови', songId: 'song-gk' }],
    albums: [{ title: 'Группа крови', albumId: 'alb-gk' }],
    isAFavorite: true,
    artworkName: 'kino.webp'
  },
  {
    artistId: 'art-ddt',
    name: 'ДДТ',
    songs: [],
    isAFavorite: false
  },
  {
    artistId: 'art-perfume',
    name: 'Perfume',
    songs: [{ title: 'ポリリズム', songId: 'song-poly' }],
    isAFavorite: true
  },
  {
    artistId: 'art-cached',
    name: 'Кино',
    songs: [],
    isAFavorite: false,
    onlineArtworkPaths: {
      picture_small: 'https://e-cdns-images.dzcdn.net/images/artist/cached1/56x56.jpg',
      picture_medium: 'https://e-cdns-images.dzcdn.net/images/artist/cached1/250x250.jpg',
      picture_xl: 'https://e-cdns-images.dzcdn.net/images/artist/cached1/1000x1000.jpg'
    }
  },
  {
    artistId: 'art-spaced',
    name: '  AC/DC & Friends  ',
    songs: [],
    isAFavorite: false
  }
];

const SAMPLE_BLACKLIST: Blacklist = {
  songBlacklist: ['song-voina'],
  folderBlacklist: ['D:/Music/BlacklistedFolder']
};

const SAMPLE_PALETTE: PaletteData = {
  paletteId: 'pal-gk',
  Vibrant: { hsl: [0.5, 0.7, 0.4], hex: '#1e88a8', population: 120 }
};

const makeRepo = (opts?: { artists?: SavableArtist[]; songs?: SavableSongData[]; albums?: SavableAlbum[] }) => {
  let artists = JSON.parse(JSON.stringify(opts?.artists ?? SAMPLE_ARTISTS)) as SavableArtist[];
  const songs = JSON.parse(JSON.stringify(opts?.songs ?? SAMPLE_SONGS)) as SavableSongData[];
  const albums = JSON.parse(JSON.stringify(opts?.albums ?? SAMPLE_ALBUMS)) as SavableAlbum[];
  const events: { dataType: string; data?: string[] }[] = [];
  let setArtistsCalls = 0;
  const generatedPaletteUrls: string[] = [];

  const repo: NetworkRepository = {
    getSongs: () => songs,
    getAlbums: () => albums,
    getArtists: () => artists,
    setArtists: (next) => {
      setArtistsCalls += 1;
      artists = next;
    },
    getUserData: () => ({}) as UserData,
    getSongsOutsideLibrary: () => [],
    getBlacklist: () => SAMPLE_BLACKLIST,
    getSongArtworkPath: (songId, isAvailable) => ({
      isDefaultArtwork: !isAvailable,
      artworkPath: isAvailable ? `nemora://artwork/${songId}` : 'default://song',
      optimizedArtworkPath: isAvailable ? `nemora://artwork/${songId}?opt=1` : 'default://song'
    }),
    getArtistArtworkPath: (artworkName) => ({
      isDefaultArtwork: !artworkName,
      artworkPath: artworkName ? `nemora://artist/${artworkName}` : 'default://artist',
      optimizedArtworkPath: artworkName ? `nemora://artist/${artworkName}?opt=1` : 'default://artist'
    }),
    getAlbumArtworkPath: (artworkName) => ({
      isDefaultArtwork: !artworkName,
      artworkPath: artworkName ? `nemora://album/${artworkName}` : 'default://album',
      optimizedArtworkPath: artworkName ? `nemora://album/${artworkName}?opt=1` : 'default://album'
    }),
    getSelectedPaletteData: (paletteId) => (paletteId === 'pal-gk' ? SAMPLE_PALETTE : undefined),
    generatePalette: async (imageUrl) => {
      generatedPaletteUrls.push(imageUrl);
      return {
        paletteId: `gen:${imageUrl}`,
        DarkVibrant: { hsl: [0.1, 0.5, 0.3], hex: '#734426', population: 42 }
      };
    },
    decrypt: async (encrypted) => encrypted,
    emitDataUpdate: (dataType, data) => {
      events.push(data ? { dataType, data } : { dataType });
    }
  };

  return {
    repo,
    state: () => ({
      setArtistsCalls,
      events,
      generatedPaletteUrls,
      artistsOnlineArtworks: artists.map((a) => ({
        artistId: a.artistId,
        onlineArtworkPaths: a.onlineArtworkPaths ?? null
      }))
    })
  };
};

// ---------------------------------------------------------------------------
// 1. hashText
// ---------------------------------------------------------------------------
const buildHashTextCases = () => {
  const inputs = [
    '',
    'a',
    'abc',
    'message digest',
    'abcdefghijklmnopqrstuvwxyz',
    'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789',
    '12345678901234567890123456789012345678901234567890123456789012345678901234567890',
    'x'.repeat(55),
    'x'.repeat(56),
    'x'.repeat(63),
    'x'.repeat(64),
    'x'.repeat(65),
    'x'.repeat(128),
    'Кино — Группа крови',
    '残酷な天使のテーゼ',
    '🎵🎶𝄞😀',
    'Abc123!@# '.repeat(400)
  ];
  const cases: { content: string; algo: string; encoding: string; ok: boolean; output?: string; error?: string }[] = [];
  for (const content of inputs) {
    for (const encoding of ['hex', 'base64'] as const) {
      cases.push({ content, algo: 'md5', encoding, ok: true, output: hashText(content, 'md5', encoding) });
    }
  }
  for (const algo of ['sha256', 'sha512'] as const) {
    try {
      hashText('hello', algo, 'hex');
    } catch (e) {
      cases.push({ content: 'hello', algo, encoding: 'hex', ok: false, error: (e as Error).message });
    }
  }
  return cases;
};

// ---------------------------------------------------------------------------
// 2. safeStorage (made-up test secrets only)
// ---------------------------------------------------------------------------
const buildSafeStorageCases = async () => {
  setSecretKeyDeriverForTests(async (secret) => new Uint8Array(scryptSync(secret, 'salt', 32)));
  const secrets = ['test-secret-alpha', 'short', 'секрет-кириллица', '日本語の秘密鍵'];
  const keyVectors = secrets.map((secret) => ({
    secret,
    keyHex: scryptSync(secret, 'salt', 32).toString('hex')
  }));

  const plaintexts = [
    '',
    'a',
    '15-byte-string!',
    '16-byte-string!!',
    '17-byte-string!!!',
    '32-byte-exact-boundary-plaintext',
    'token:Звезда-по-имени-Солнце',
    '残酷な天使のテーゼ 🎵',
    'long-token-'.repeat(80)
  ];

  const origGetRandomValues = globalThis.crypto.getRandomValues.bind(globalThis.crypto);
  const roundtrips: {
    secret: string;
    ivHex: string;
    plaintext: string;
    encrypted: string;
    decrypted: string;
    compareMatch: boolean;
    compareWrongPlain: boolean;
    compareUpperHex: boolean;
  }[] = [];

  for (let i = 0; i < plaintexts.length; i += 1) {
    const secret = secrets[i % secrets.length];
    const plaintext = plaintexts[i];
    const iv = new Uint8Array(16);
    for (let b = 0; b < 16; b += 1) iv[b] = ((i + 1) * 31 + b * 17) & 0xff;
    const ivHex = Buffer.from(iv).toString('hex');

    setBuildEnvOverrideForTests({ MAIN_VITE_ENCRYPTION_SECRET: secret });
    (globalThis.crypto as { getRandomValues: typeof crypto.getRandomValues }).getRandomValues = (<T extends ArrayBufferView>(arr: T): T => {
      new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength).set(iv);
      return arr;
    }) as typeof crypto.getRandomValues;

    const encrypted = await safeEncrypt(plaintext);
    (globalThis.crypto as { getRandomValues: typeof crypto.getRandomValues }).getRandomValues = origGetRandomValues;

    const decrypted = await safeDecrypt(encrypted);
    const compareMatch = await safeCompare(plaintext, encrypted);
    const compareWrongPlain = await safeCompare(`${plaintext}!`, encrypted);
    const compareUpperHex = await safeCompare(plaintext, encrypted.toUpperCase());

    roundtrips.push({
      secret,
      ivHex,
      plaintext,
      encrypted,
      decrypted,
      compareMatch,
      compareWrongPlain,
      compareUpperHex
    });
  }

  const sampleEnc = roundtrips[1].encrypted;
  const tamperedLastByte =
    sampleEnc.slice(0, -2) + ((Number.parseInt(sampleEnc.slice(-2), 16) ^ 0xff).toString(16).padStart(2, '0'));

  const failureInputs = [
    { name: 'wrong_secret', secret: 'wrong-secret', encrypted: sampleEnc },
    { name: 'empty_secret', secret: '', encrypted: sampleEnc },
    { name: 'empty_ciphertext', secret: secrets[1], encrypted: '' },
    { name: 'short_iv', secret: secrets[1], encrypted: '00112233' },
    { name: 'iv_only', secret: secrets[1], encrypted: '00'.repeat(16) },
    { name: 'truncated_block', secret: secrets[1], encrypted: sampleEnc.slice(0, -4) },
    { name: 'tampered_padding', secret: secrets[1], encrypted: tamperedLastByte },
    { name: 'garbage_short', secret: secrets[1], encrypted: 'not-hex' }
  ];

  const failures: { name: string; secret: string; encrypted: string; decryptOk: boolean; compareResult: boolean }[] = [];
  for (const item of failureInputs) {
    setBuildEnvOverrideForTests(item.secret === '' ? { MAIN_VITE_ENCRYPTION_SECRET: '' } : { MAIN_VITE_ENCRYPTION_SECRET: item.secret });
    let decryptOk = false;
    try {
      await safeDecrypt(item.encrypted);
      decryptOk = true;
    } catch {
      decryptOk = false;
    }
    const compareResult = await safeCompare('a', item.encrypted);
    failures.push({ ...item, decryptOk, compareResult });
  }

  setSecretKeyDeriverForTests(undefined);
  setBuildEnvOverrideForTests(undefined);
  return { keyVectors, roundtrips, failures };
};

// ---------------------------------------------------------------------------
// 3. similarity (didyoumean2 with exact options from getArtistInfoFromNet.ts)
// ---------------------------------------------------------------------------
const buildSimilarityCases = () => {
  type SimCandidate = { name: unknown; id: number };
  const runSim = (input: string, candidates: SimCandidate[]): number | null => {
    const matched = stringSimilarity(input, candidates as unknown as Record<string, unknown>[], {
      caseSensitive: false,
      matchPath: ['name'],
      returnType: ReturnTypeEnums.FIRST_CLOSEST_MATCH
    }) as unknown as SimCandidate | null;
    return matched ? matched.id : null;
  };

  const pairs: { label: string; input: string; names: (string | null | number)[] }[] = [
    // Exact & case
    { label: 'exact_ascii', input: 'Daft Punk', names: ['Justice', 'Daft Punk', 'Air'] },
    { label: 'case_ascii', input: 'daft punk', names: ['DAFT PUNK', 'Daft'] },
    { label: 'cyrillic_exact', input: 'Кино', names: ['Кинохроника', 'Кино', 'Алиса'] },
    { label: 'cyrillic_case', input: 'КИНО', names: ['кинохроника', 'кино'] },
    { label: 'cyrillic_yo_case', input: 'Ёлка', names: ['ёлка', 'елка'] },
    { label: 'cyrillic_yo_vs_ye', input: 'елка', names: ['ёлка', 'белка'] },
    { label: 'cyrillic_nfd_yo', input: 'е\u0308лка', names: ['елка', 'ёлка'] },
    { label: 'cyrillic_nfd_short_i', input: 'Виктор Цои\u0306', names: ['Виктор Цой', 'Виктор Цои'] },
    { label: 'cyrillic_long', input: 'Наутилус Помпилиус', names: ['Наутилус Помпилиус (Live)', 'Наутилус Помпилиус', 'Наутилус'] },
    { label: 'cyrillic_molchat', input: 'Молчат Дома', names: ['Molchat Doma', 'Молчат Дома', 'Молчат'] },
    { label: 'cyrillic_zemfira', input: 'Земфира', names: ['Земфира Рамазанова', 'земфира'] },
    // Japanese (Kanji, Hiragana, Katakana, full-width space, dakuten)
    { label: 'jp_exact', input: '高橋洋子', names: ['高橋優', '高橋洋子', '林原めぐみ'] },
    { label: 'jp_partial', input: '米津玄師', names: ['米津玄師 (Kenshi Yonezu)', '米津玄', '米津'] },
    { label: 'jp_hiragana_vs_katakana', input: 'あいうえお', names: ['アイウエオ', 'あいうえか'] },
    { label: 'jp_dakuten_nfd', input: 'か\u0309きくけこ', names: ['かきくけこ', 'がきくけこ'] },
    { label: 'jp_fullwidth_space', input: '星野\u3000源', names: ['星野 源', '星野源'] },
    { label: 'jp_long_over_32', input: '東京スカパラダイスオーケストラ feat. テストアーティスト名がとても長い文字列', names: ['東京スカパラダイスオーケストラ feat. テストアーティスト名がとても長い文字列!', '東京スカパラダイスオーケストラ'] },
    // Diacritics & lodash.deburr table
    { label: 'diacritics_bjork', input: 'Björk', names: ['Bjork', 'Bjor'] },
    { label: 'diacritics_sigur_ros', input: 'Sigur Rós', names: ['Sigur Ros', 'Sigur'] },
    { label: 'diacritics_nfd_vs_nfc', input: 'Beyonce\u0301', names: ['Beyoncé', 'Beyonce'] },
    { label: 'diacritics_motley', input: 'Mötley Crüe', names: ['Motley Crue', 'Motley'] },
    { label: 'diacritics_dvorak', input: 'Antonín Dvořák', names: ['Antonin Dvorak', 'Dvorak'] },
    { label: 'diacritics_german_eszett', input: 'Rammstein Straße', names: ['Rammstein Strasse', 'Rammstein Strase'] },
    { label: 'diacritics_ae_ligature', input: 'Ænima', names: ['Aenima', 'Anima'] },
    { label: 'diacritics_oe_ligature', input: 'Cœur de Pirate', names: ['Coeur de Pirate', 'Cur de Pirate'] },
    { label: 'diacritics_thorn', input: 'Þór', names: ['Thor', 'Tor'] },
    { label: 'diacritics_polish_l', input: 'Łódź', names: ['Lodz', 'Odz'] },
    { label: 'diacritics_turkish_I', input: 'İstanbul', names: ['Istanbul', 'istanbul'] },
    { label: 'diacritics_dotless_i', input: 'Aydın', names: ['Aydin', 'Aydn'] },
    { label: 'diacritics_n_apostrophe', input: 'ŉTest', names: ["'nTest", 'nTest'] },
    { label: 'diacritics_long_s', input: 'ſong', names: ['ssong', 'song'] },
    { label: 'diacritics_ij', input: 'Ĳssel', names: ['IJssel', 'Issel'] },
    { label: 'diacritics_combining_symbol', input: 'A\u20D0B\uFE20C', names: ['ABC', 'A B C'] },
    { label: 'greek_final_sigma', input: 'ΟΔΥΣΣΕΥΣ', names: ['οδυσσευς', 'οδυσσευσ'] },
    // UTF-16 surrogate pairs (astral plane)
    { label: 'utf16_emoji_pair', input: '🎵A', names: ['🎵B', '🎶A', 'XA'] },
    { label: 'utf16_emoji_threshold_1', input: '🎵ab', names: ['🎶ab', 'xxab'] },
    { label: 'utf16_emoji_threshold_2', input: '😀😀', names: ['😀😁', '😁😁', 'ab'] },
    { label: 'utf16_musical_clef', input: '𝄞abc', names: ['𝄢abc', 'Xabc'] },
    { label: 'utf16_cjk_ext_b', input: '𠀀𠀁𠀂', names: ['𠀀𠀁𠀃', '𠀄𠀅𠀆'] },
    { label: 'utf16_surrogate_vs_bmp', input: '😀x', names: ['ax', 'abx'] },
    // Near threshold 0.4
    { label: 'threshold_exact_0_4_len5', input: 'abcde', names: ['abxyz'] }, // (5-3)/5 = 0.4 -> match!
    { label: 'threshold_below_0_4_len5', input: 'abcde', names: ['awxyz'] }, // (5-4)/5 = 0.2 -> null
    { label: 'threshold_exact_0_4_len10', input: 'abcdefghij', names: ['abcdxxxxxx'] }, // (10-6)/10 = 0.4 -> match!
    { label: 'threshold_below_0_4_len8', input: 'abcdefgh', names: ['abcxxxxx'] }, // (8-5)/8 = 0.375 -> null
    { label: 'threshold_above_0_4_len7', input: 'abcdefg', names: ['abcxxxx'] }, // (7-4)/7 = 0.4285 -> match!
    { label: 'threshold_below_0_4_len3', input: 'abc', names: ['axy'] }, // (3-2)/3 = 0.333 -> null
    { label: 'threshold_exact_0_5_len2', input: 'ab', names: ['ax'] }, // 0.5 -> match!
    { label: 'threshold_zero_len1', input: 'a', names: ['b'] }, // 0 -> null
    { label: 'threshold_one_len1', input: 'a', names: ['A'] }, // 1 -> match!
    // Ties: first candidate with max score wins
    { label: 'tie_first_wins_exact', input: 'Echo', names: ['echo', 'ECHO', 'Echo'] },
    { label: 'tie_first_wins_partial', input: 'abcde', names: ['abcd1', 'abcd2', 'abcd3'] },
    { label: 'tie_after_worse', input: 'abcde', names: ['zzzzz', 'abcd2', 'abcd1'] },
    { label: 'tie_cyrillic', input: 'Звезда', names: ['Звезды', 'Звезду', 'Звездa'] },
    // Whitespace rules
    { label: 'ws_trim_and_collapse', input: '  Daft  \t\n  Punk  ', names: ['Daft Punk', 'DaftPunk'] },
    { label: 'ws_nbsp_and_bom', input: '\uFEFF\u00A0A\u2003B\u00A0', names: ['A B', 'AB'] },
    { label: 'ws_nel_not_js_ws', input: '\u0085abc\u0085', names: ['abc', '\u0085abc\u0085'] },
    // Empty & malformed
    { label: 'empty_input', input: '', names: ['', 'a', 'abc'] },
    { label: 'ws_only_input', input: '   \t\n  ', names: ['   ', 'a'] },
    { label: 'empty_list', input: 'Kino', names: [] },
    { label: 'non_string_names', input: 'Test', names: [null, 123, '', 'Test Band'] },
    { label: 'all_empty_names', input: 'Test', names: ['', '   ', null] },
    // Long strings (> 32 UTF-16 units, exercises myers_x)
    {
      label: 'long_over_32_close',
      input: 'King Gizzard & The Lizard Wizard Live at Red Rocks',
      names: [
        'King Gizzard & The Lizard Wizard',
        'King Gizzard and The Lizard Wizard Live at Red Rocks',
        'Completely Unrelated Long Band Name Over Thirty Two Chars'
      ]
    },
    {
      label: 'long_over_64_close',
      input: 'The Quick Brown Fox Jumps Over The Lazy Dog Orchestra Featuring Guest Vocalists 2026',
      names: [
        'The Quick Brown Fox Jumps Over The Lazy Dog Orchestra Featuring Guest Vocalist 2025',
        'The Quick Brown Fox'
      ]
    }
  ];

  // Add deterministic generated artist-like pairs near threshold, with Cyrillic, Japanese, Latin, emoji.
  let seed = 20261215;
  const rand = () => {
    seed |= 0;
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const int = (n: number) => Math.floor(rand() * n);
  const alphabet = [
    'a', 'b', 'c', 'e', 'é', 'ö', 'ß', 'Æ', 'Ł', ' ', 'А', 'б', 'ё', 'Й', 'к', 'я',
    'あ', 'カ', '漢', '字', '🎵', '😀', '\u0301'
  ];
  const makeWord = (len: number) => Array.from({ length: len }, () => alphabet[int(alphabet.length)]).join('');
  const mutateWord = (s: string, edits: number) => {
    const chars = [...s];
    for (let e = 0; e < edits; e += 1) {
      const op = int(3);
      if (op === 0 && chars.length > 0) chars.splice(int(chars.length), 1);
      else if (op === 1) chars.splice(int(chars.length + 1), 0, alphabet[int(alphabet.length)]);
      else if (chars.length > 0) chars[int(chars.length)] = alphabet[int(alphabet.length)];
    }
    return chars.join('');
  };

  for (let i = 0; i < 120; i += 1) {
    const input = makeWord(2 + int(18));
    const count = 1 + int(6);
    const names = Array.from({ length: count }, () =>
      rand() < 0.55 ? mutateWord(input, 1 + int(Math.max(4, input.length))) : makeWord(1 + int(15))
    );
    pairs.push({ label: `rand_${i}`, input, names });
  }

  return pairs.map(({ label, input, names }) => {
    const candidates = names.map((name, id) => ({ name, id }));
    return { label, input, names, matchedIndex: runSim(input, candidates) };
  });
};

// ---------------------------------------------------------------------------
// 4. Win32 path normalize & blacklist
// ---------------------------------------------------------------------------
const buildPathCases = () => {
  const paths = [
    '',
    '.',
    '..',
    '/',
    '\\',
    'C:',
    'C:\\',
    'C:/',
    'C:/Music//Rock/./../Pop/song.mp3',
    'D:\\Music\\Кино\\..\\Perfume\\ポリリズム.flac',
    '\\\\server\\share\\folder\\..\\track.mp3',
    '//server/share/',
    'relative/a/../b/./c/',
    '../../outside/file.mp3'
  ];
  const normalized = paths.map((input) => ({ input, output: normalizeWin32Path(input) }));
  const blacklistChecks = [
    { songId: 'song-voina', songPath: 'D:\\Music\\Kino\\02 Война.flac' },
    { songId: 'song-prohozhiy', songPath: 'D:\\Music\\BlacklistedFolder\\sub\\Прохожий.mp3' },
    { songId: 'song-prohozhiy', songPath: 'D:/Music/BlacklistedFolder/sub/Прохожий.mp3' },
    { songId: 'song-gk', songPath: 'D:\\Music\\Kino\\01 Группа крови.flac' }
  ].map((c) => ({
    ...c,
    isBlacklisted: isSongBlacklisted({ getBlacklist: () => SAMPLE_BLACKLIST }, c.songId, c.songPath)
  }));
  return { normalized, blacklistChecks };
};

// ---------------------------------------------------------------------------
// 5-12. HTTP modules
// ---------------------------------------------------------------------------
async function main() {
  const hashTextCases = buildHashTextCases();
  const safeStorageCases = await buildSafeStorageCases();
  const similarityCases = buildSimilarityCases();
  const pathCases = buildPathCases();

  // 5. translateText
  const translateCases = [];
  const translateInputs = [
    { key: 'found_multiline', text: '残酷な天使のテーゼ\n少年よ神話になれ', targetLanguage: 'en' },
    { key: 'found_cyrillic', text: 'Звезда по имени Солнце\nДве тысячи лет война', targetLanguage: 'en' },
    { key: 'found_mixed_entries', text: 'Line 1 & 2 = 3 + 4 ~ ! * ( ) \' %', targetLanguage: '' },
    { key: 'found_missing_src', text: 'Hello', targetLanguage: 'ru' },
    { key: 'found_null_src', text: 'Hello', targetLanguage: 'ja' },
    { key: 'found_numeric_src', text: 'Hello', targetLanguage: 'zh-CN' },
    { key: 'found_empty_src', text: 'Hello', targetLanguage: 'de' },
    { key: 'empty_sentences', text: '', targetLanguage: 'en' },
    { key: 'missing_sentences', text: 'abc', targetLanguage: 'en' },
    { key: 'null_sentences', text: 'abc', targetLanguage: 'en' },
    { key: 'http_429', text: 'abc', targetLanguage: 'en' },
    { key: 'http_500', text: 'abc', targetLanguage: 'en' },
    { key: 'html_200', text: 'abc', targetLanguage: 'en' },
    { key: 'json_null', text: 'abc', targetLanguage: 'en' }
  ];
  for (const c of translateInputs) {
    const response = TRANSLATE_RES[c.key];
    const run = await withStubbedFetch(() => response, () => translateText(c.text, c.targetLanguage));
    translateCases.push({
      name: c.key,
      text: c.text,
      targetLanguage: c.targetLanguage,
      response,
      ...run
    });
  }

  // 6. fetchSongArtworksFromSpotify
  const spotifyArtCases = [];
  const spotifyArtInputs = [
    { key: 'standard_3_sizes', spotifySongId: '4cOdK2wGLETKBW3PvgPWqT' },
    { key: 'unsorted_sizes', spotifySongId: 'track with spaces & ? = # + % ~ ! \' ( ) *' },
    { key: 'threshold_200', spotifySongId: 'Кино/曲' },
    { key: 'only_small_thumbnails', spotifySongId: '' },
    { key: 'ties_and_missing_width', spotifySongId: 'ties123' },
    { key: 'no_width_only', spotifySongId: 'nowidth' },
    { key: 'empty_images', spotifySongId: 'empty' },
    { key: 'missing_album', spotifySongId: 'noalbum' },
    { key: 'null_album', spotifySongId: 'nullalbum' },
    { key: 'http_404', spotifySongId: 'missing' },
    { key: 'http_500', spotifySongId: 'err500' },
    { key: 'html_200', spotifySongId: 'html' },
    { key: 'json_null', spotifySongId: 'null' }
  ];
  for (const c of spotifyArtInputs) {
    const response = SPOTIFY_ART_RES[c.key];
    const run = await withStubbedFetch(() => response, () => fetchSongArtworksFromSpotify(c.spotifySongId));
    spotifyArtCases.push({
      name: c.key,
      spotifySongId: c.spotifySongId,
      response,
      ...run,
      value: run.ok ? (run.value ?? null) : undefined
    });
  }

  // 7. fetchSongInfoFromLastFM
  const lastFmSongInfoCases = [];
  const songInfoScenarios: {
    name: string;
    online: boolean;
    apiKey: string | null;
    songTitle: string;
    artistNames: string[];
    responseKey: string;
  }[] = [
    ...Object.keys(LASTFM_TRACK_RES).map((key) => ({
      name: key,
      online: true,
      apiKey: 'TEST_LASTFM_KEY',
      songTitle: '  Звезда по имени Солнце  ',
      artistNames: ['  Кино  ', 'Виктор Цой'],
      responseKey: key
    })),
    { name: 'offline_first', online: false, apiKey: null, songTitle: 'Track', artistNames: [], responseKey: 'found_full' },
    { name: 'missing_api_key', online: true, apiKey: null, songTitle: 'Track', artistNames: ['Artist'], responseKey: 'found_full' },
    { name: 'empty_api_key', online: true, apiKey: '', songTitle: 'Track', artistNames: ['Artist'], responseKey: 'found_full' },
    { name: 'empty_artist_names', online: true, apiKey: 'TEST_LASTFM_KEY', songTitle: 'Track', artistNames: [], responseKey: 'found_full' }
  ];
  for (const s of songInfoScenarios) {
    setOnline(s.online);
    setBuildEnvOverrideForTests(s.apiKey === null ? {} : { MAIN_VITE_LAST_FM_API_KEY: s.apiKey });
    const response = LASTFM_TRACK_RES[s.responseKey];
    const run = await withStubbedFetch(() => response, () => fetchSongInfoFromLastFM(s.songTitle, s.artistNames));
    lastFmSongInfoCases.push({ ...s, response, ...run });
  }

  // 8. lastFm/getArtistInfoFromLastFM
  const lastFmArtistInfoCases = [];
  const artistInfoScenarios: {
    name: string;
    online: boolean;
    apiKey: string | null;
    artistName: string;
    responseKey: string;
  }[] = [
    ...Object.keys(LASTFM_ARTIST_RES).map((key) => ({
      name: key,
      online: true,
      apiKey: 'TEST_LASTFM_KEY',
      artistName: '  Кино  ',
      responseKey: key
    })),
    { name: 'offline', online: false, apiKey: null, artistName: 'Кино', responseKey: 'found_full' },
    { name: 'missing_api_key', online: true, apiKey: null, artistName: 'Кино', responseKey: 'found_full' },
    // Quirk: typeof '' === 'string' passes in getArtistInfoFromLastFM!
    { name: 'empty_api_key_allowed', online: true, apiKey: '', artistName: 'Perfume', responseKey: 'found_minimal' }
  ];
  for (const s of artistInfoScenarios) {
    setOnline(s.online);
    setBuildEnvOverrideForTests(s.apiKey === null ? {} : { MAIN_VITE_LAST_FM_API_KEY: s.apiKey });
    const response = LASTFM_ARTIST_RES[s.responseKey];
    const run = await withStubbedFetch(() => response, () => getArtistInfoFromLastFM(s.artistName));
    lastFmArtistInfoCases.push({ ...s, response, ...run });
  }

  // 9. lastFm/getAlbumInfoFromLastFM
  const lastFmAlbumInfoCases = [];
  const albumInfoScenarios: {
    name: string;
    online: boolean;
    apiKey: string | null;
    albumId: string;
    responseKey: string;
  }[] = [
    ...Object.keys(LASTFM_ALBUM_RES).map((key) => ({
      name: key,
      online: true,
      apiKey: 'TEST_LASTFM_KEY',
      albumId: key === 'found_single_tag_object' ? 'alb-game' : 'alb-gk',
      responseKey: key
    })),
    { name: 'album_no_artists', online: true, apiKey: 'TEST_LASTFM_KEY', albumId: 'alb-no-artists', responseKey: 'found_empty_tags_string' },
    { name: 'album_not_in_library', online: true, apiKey: 'TEST_LASTFM_KEY', albumId: 'alb-missing', responseKey: 'found_multi_tracks' },
    { name: 'offline', online: false, apiKey: 'TEST_LASTFM_KEY', albumId: 'alb-gk', responseKey: 'found_multi_tracks' },
    { name: 'missing_api_key', online: true, apiKey: null, albumId: 'alb-gk', responseKey: 'found_multi_tracks' },
    { name: 'empty_api_key', online: true, apiKey: '', albumId: 'alb-gk', responseKey: 'found_multi_tracks' }
  ];
  for (const s of albumInfoScenarios) {
    setOnline(s.online);
    setBuildEnvOverrideForTests(s.apiKey === null ? {} : { MAIN_VITE_LAST_FM_API_KEY: s.apiKey });
    const { repo } = makeRepo();
    const response = LASTFM_ALBUM_RES[s.responseKey];
    const run = await withStubbedFetch(() => response, () => getAlbumInfoFromLastFM(repo, s.albumId));
    lastFmAlbumInfoCases.push({
      ...s,
      response,
      ...run,
      value: run.ok ? (run.value ?? null) : undefined
    });
  }

  // 10. lastFm/getSimilarTracks
  const lastFmSimilarCases = [];
  const similarScenarios: {
    name: string;
    online: boolean;
    apiKey: string | null;
    songId: string;
    responseKey: string;
  }[] = [
    ...Object.keys(LASTFM_SIMILAR_RES).map((key) => ({
      name: key,
      online: true,
      apiKey: 'TEST_LASTFM_KEY',
      songId: 'song-gk',
      responseKey: key
    })),
    { name: 'multi_artists_song', online: true, apiKey: 'TEST_LASTFM_KEY', songId: 'song-prohozhiy', responseKey: 'found_several' },
    { name: 'no_artists_song', online: true, apiKey: 'TEST_LASTFM_KEY', songId: 'song-no-artists', responseKey: 'found_empty' },
    { name: 'missing_song', online: true, apiKey: 'TEST_LASTFM_KEY', songId: 'song-missing', responseKey: 'found_several' },
    { name: 'offline', online: false, apiKey: 'TEST_LASTFM_KEY', songId: 'song-gk', responseKey: 'found_several' },
    { name: 'missing_api_key', online: true, apiKey: null, songId: 'song-gk', responseKey: 'found_several' },
    { name: 'empty_api_key', online: true, apiKey: '', songId: 'song-gk', responseKey: 'found_several' }
  ];
  for (const s of similarScenarios) {
    setOnline(s.online);
    setBuildEnvOverrideForTests(s.apiKey === null ? {} : { MAIN_VITE_LAST_FM_API_KEY: s.apiKey });
    const { repo } = makeRepo();
    const response = LASTFM_SIMILAR_RES[s.responseKey];
    const run = await withStubbedFetch(() => response, () => getSimilarTracks(repo, s.songId));
    lastFmSimilarCases.push({
      ...s,
      response,
      ...run,
      value: run.ok ? (run.value ?? null) : undefined
    });
  }

  // 11. getArtistInfoFromNet
  const artistInfoFromNetCases = [];
  const artistNetScenarios: {
    name: string;
    online: boolean;
    apiKey: string | null;
    emptyRepo?: boolean;
    artistId: string;
    deezerKey: string;
    lastFmKey: string;
  }[] = [
    { name: 'found_full_kino', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'found_several', lastFmKey: 'found_full' },
    { name: 'found_fallback_images', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-perfume', deezerKey: 'found_fallback_images', lastFmKey: 'found_minimal' },
    { name: 'found_no_xl', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-perfume', deezerKey: 'found_no_xl', lastFmKey: 'found_minimal' },
    { name: 'placeholder_rejected', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'found_placeholder_images', lastFmKey: 'found_full' },
    { name: 'placeholder_blocks_fallback', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'found_placeholder_blocks_fallback', lastFmKey: 'found_full' },
    { name: 'no_close_match', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'found_no_close_match', lastFmKey: 'found_full' },
    { name: 'deezer_zero', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'not_found_zero', lastFmKey: 'found_full' },
    { name: 'deezer_error_body', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'error_body', lastFmKey: 'found_full' },
    { name: 'deezer_http_502', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'http_502', lastFmKey: 'found_full' },
    { name: 'deezer_html_200', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'html_200', lastFmKey: 'found_full' },
    { name: 'cached_artworks_skips_deezer', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-cached', deezerKey: 'not_found_zero', lastFmKey: 'found_full' },
    { name: 'double_encode_special_chars', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-spaced', deezerKey: 'not_found_zero', lastFmKey: 'found_minimal' },
    { name: 'lastfm_error', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'found_several', lastFmKey: 'not_found_error' },
    { name: 'lastfm_missing_bio', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'found_several', lastFmKey: 'found_missing_bio' },
    { name: 'offline', online: false, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-kino', deezerKey: 'found_several', lastFmKey: 'found_full' },
    { name: 'artist_not_found', online: true, apiKey: 'TEST_LASTFM_KEY', artistId: 'art-unknown', deezerKey: 'found_several', lastFmKey: 'found_full' },
    { name: 'empty_artists_repo', online: true, apiKey: 'TEST_LASTFM_KEY', emptyRepo: true, artistId: 'art-kino', deezerKey: 'found_several', lastFmKey: 'found_full' }
  ];
  for (const s of artistNetScenarios) {
    setOnline(s.online);
    setBuildEnvOverrideForTests(s.apiKey === null ? {} : { MAIN_VITE_LAST_FM_API_KEY: s.apiKey });
    const { repo, state } = makeRepo({ artists: s.emptyRepo ? [] : SAMPLE_ARTISTS });
    const deezerResponse = DEEZER_ARTIST_RES[s.deezerKey];
    const lastFmResponse = LASTFM_ARTIST_RES[s.lastFmKey];
    const run = await withStubbedFetch(
      (req) => {
        if (req.url.startsWith('https://api.deezer.com/')) return deezerResponse;
        if (req.url.startsWith('http://ws.audioscrobbler.com/')) return lastFmResponse;
        throw new Error(`Unexpected URL ${req.url}`);
      },
      () => getArtistInfoFromNet(repo, s.artistId)
    );
    artistInfoFromNetCases.push({
      ...s,
      deezerResponse,
      lastFmResponse,
      repoState: state(),
      ...run
    });
  }

  // 12. fetchSongMetadataFromInternet & searchSongMetadataResultsInInternet (including cache sequence!)
  setOnline(true);
  const metadataSearchCases = [];
  const metadataSearchScenarios: {
    name: string;
    apiKey: string | null;
    songTitle: string;
    songArtists: string[] | null;
    itunesKey: string;
    deezerKey: string;
    lastFmKey: string;
  }[] = [
    { name: 'all_found', apiKey: 'TEST_LASTFM_KEY', songTitle: 'Группа крови', songArtists: ['Кино'], itunesKey: 'found_several', deezerKey: 'found_several', lastFmKey: 'found_full' },
    { name: 'empty_artists', apiKey: 'TEST_LASTFM_KEY', songTitle: '残酷な天使のテーゼ', songArtists: [], itunesKey: 'found_bad_date', deezerKey: 'not_found_empty', lastFmKey: 'found_no_album_no_tags' },
    { name: 'null_artists', apiKey: 'TEST_LASTFM_KEY', songTitle: 'Quirk Track', songArtists: null, itunesKey: 'not_found_zero', deezerKey: 'not_found_empty', lastFmKey: 'found_no_album_no_tags' },
    { name: 'multi_artists_empty_key', apiKey: '', songTitle: 'Song Title', songArtists: ['Artist A', 'Artist B'], itunesKey: 'empty_error_message', deezerKey: 'found_several', lastFmKey: 'found_empty_album_title' },
    { name: 'null_lastfm_album', apiKey: 'TEST_LASTFM_KEY', songTitle: 'Null Fields', songArtists: ['Test Artist'], itunesKey: 'not_found_zero', deezerKey: 'not_found_empty', lastFmKey: 'found_null_album' },
    { name: 'lastfm_error_json_is_empty_ok', apiKey: 'TEST_LASTFM_KEY', songTitle: 'Missing', songArtists: ['Nobody'], itunesKey: 'error_message', deezerKey: 'error_body', lastFmKey: 'not_found_error' },
    { name: 'itunes_and_deezer_fail_lastfm_ok', apiKey: 'TEST_LASTFM_KEY', songTitle: 'Only LastFM', songArtists: ['Кино'], itunesKey: 'http_403', deezerKey: 'http_500', lastFmKey: 'found_full' },
    { name: 'lastfm_missing_key_others_ok', apiKey: null, songTitle: 'No Key', songArtists: ['Artist'], itunesKey: 'found_several', deezerKey: 'found_several', lastFmKey: 'found_full' },
    { name: 'all_providers_fail', apiKey: null, songTitle: 'All Fail', songArtists: ['Nobody'], itunesKey: 'http_403', deezerKey: 'html_200', lastFmKey: 'http_500' },
    { name: 'all_providers_html', apiKey: 'TEST_LASTFM_KEY', songTitle: 'Html Fail', songArtists: ['Nobody'], itunesKey: 'html_200', deezerKey: 'html_200', lastFmKey: 'html_200' }
  ];

  // Also record cache lookups after key steps to verify exact cache semantics!
  const metadataFetchSteps = [];
  for (const s of metadataSearchScenarios) {
    setBuildEnvOverrideForTests(s.apiKey === null ? {} : { MAIN_VITE_LAST_FM_API_KEY: s.apiKey });
    const itunesResponse = ITUNES_SEARCH_RES[s.itunesKey];
    const deezerResponse = DEEZER_SEARCH_RES[s.deezerKey];
    const lastFmResponse = LASTFM_TRACK_RES[s.lastFmKey];
    const run = await withStubbedFetch(
      (req) => {
        if (req.url.startsWith('https://itunes.apple.com/')) return itunesResponse;
        if (req.url.startsWith('https://api.deezer.com/')) return deezerResponse;
        if (req.url.startsWith('http://ws.audioscrobbler.com/')) return lastFmResponse;
        throw new Error(`Unexpected URL ${req.url}`);
      },
      () => searchSongMetadataResultsInInternet(s.songTitle, s.songArtists as unknown as string[])
    );
    metadataSearchCases.push({
      ...s,
      itunesResponse,
      deezerResponse,
      lastFmResponse,
      ...run
    });

    // Probe caches right after this search!
    const itunesHit = await fetchSongMetadataFromInternet('ITUNES', '1440857781');
    const itunesMiss = await fetchSongMetadataFromInternet('ITUNES', 'does-not-exist');
    const lastFmHit = await fetchSongMetadataFromInternet('LAST_FM', 'Звезда по имени Солнце');
    const lastFmEmptyAlbum = await fetchSongMetadataFromInternet('LAST_FM', 'No Album Name');
    metadataFetchSteps.push({
      afterSearch: s.name,
      itunesHit: itunesHit ?? null,
      itunesMiss: itunesMiss ?? null,
      lastFmHit: lastFmHit ?? null,
      lastFmEmptyAlbum: lastFmEmptyAlbum ?? null
    });
  }

  // Deezer track fetch cases
  const deezerTrackCases = [];
  for (const key of Object.keys(DEEZER_TRACK_RES)) {
    const response = DEEZER_TRACK_RES[key];
    const sourceId = key === 'found_full' ? '3135556' : key === 'found_missing_album_and_bad_date' ? '42' : '43';
    const run = await withStubbedFetch(() => response, () => fetchSongMetadataFromInternet('DEEZER', sourceId));
    deezerTrackCases.push({
      name: key,
      sourceId,
      response,
      ...run,
      value: run.ok ? (run.value ?? null) : undefined
    });
  }

  setBuildEnvOverrideForTests(undefined);

  const out = {
    meta: {
      nodeVersion: process.version,
      tzOffsetMin: -new Date(0).getTimezoneOffset()
    },
    repositoryFixture: {
      songs: SAMPLE_SONGS,
      albums: SAMPLE_ALBUMS,
      artists: SAMPLE_ARTISTS,
      blacklist: SAMPLE_BLACKLIST,
      palette: SAMPLE_PALETTE
    },
    hashText: hashTextCases,
    safeStorage: safeStorageCases,
    similarity: similarityCases,
    paths: pathCases,
    translateText: translateCases,
    spotifyArtworks: spotifyArtCases,
    lastFmSongInfo: lastFmSongInfoCases,
    lastFmArtistInfo: lastFmArtistInfoCases,
    lastFmAlbumInfo: lastFmAlbumInfoCases,
    lastFmSimilarTracks: lastFmSimilarCases,
    artistInfoFromNet: artistInfoFromNetCases,
    metadataSearch: metadataSearchCases,
    metadataCacheAfterSearch: metadataFetchSteps,
    deezerTrackFetch: deezerTrackCases
  };

  process.stdout.write(JSON.stringify(out, null, 1));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
