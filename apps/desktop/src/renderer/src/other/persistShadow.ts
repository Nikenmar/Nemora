/**
 * PLAN/21 P21.4: the view's local state in the core, slice by slice - in shadow.
 *
 * The view keeps its state in one webview `localStorage` blob (`utils/localStorage.ts`). Each slice
 * is now also written to the core (`persist_write`: device settings `view.<slice>`, and the queue
 * as the core's `queue_items`), and at every start the core's copy, written by the last session,
 * is compared with the blob the view loaded (`persist_read`). Every difference goes to the shadow
 * log (`nemora.persist.shadowLog`, the last 50, and the console).
 *
 * The switch, `nemora.persist.readFromCore` (on since 2026-11-03; "0" turns it off): at a start the
 * core restores every slice the blob does not have - all of them when the webview's storage was
 * cleared. Where both have a slice the blob's stays, unless someone else (the native build) wrote
 * the core after this view did: then the core's copy is the newer and wins (`slicesToRestore`).
 * The view's own keys in `LOCAL_KEYS` (sound, headphone correction, resume point) are written and
 * restored the same way. The blob is kept and written as before; the core becomes the only home
 * once the native build replaces the web view.
 */
import { ipc } from '@platform/ipc';
import { registerFlush } from '@platform/runtime/flush';

import { LOADED_LOCAL_STORAGE_TEXT, dispatch, store } from '../store';
import { LOCAL_KEYS, LOCAL_KEY_CHANGED } from './localKeys';

export const SLICES = [
  'preferences',
  'playback',
  'queue',
  'ignoredSeparateArtists',
  'ignoredSongsWithFeatArtists',
  'ignoredDuplicates',
  'sortingStates',
  'equalizerPreset',
  'lyricsEditorSettings',
  'duels'
] as const satisfies readonly (keyof LocalStorage)[];

export const READ_FROM_CORE_KEY = 'nemora.persist.readFromCore';
export const SHADOW_LOG_KEY = 'nemora.persist.shadowLog';
const LOG_LIMIT = 50;
const WRITE_DELAY_MS = 1500;
/** How long a quit waits for the last write. */
const FLUSH_TIMEOUT_MS = 2000;

/** The core's copy, parsed: each slice the core has, and its own queue. */
type CoreSlices = Partial<Record<(typeof SLICES)[number], unknown>> & {
  coreQueue?: { songIds: string[]; index: number; positionMs: number } | null;
};
export type ShadowEntry = { at: number; slice: string; detail: string };
/** The entry that says, beside a difference, when the core last took a write. */
export const LAST_WRITE_SLICE = 'core last written';

/** JSON with object keys sorted: the core keeps keys in its own order. */
export const canonical = (value: unknown): string =>
  JSON.stringify(value, (_key, v: unknown) =>
    v && typeof v === 'object' && !Array.isArray(v)
      ? Object.fromEntries(Object.entries(v as Record<string, unknown>).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : v
  );

/** Where the core's copy and the blob differ, slice by slice (empty: they agree). */
export const compareSlices = (blob: LocalStorage, core: CoreSlices): Omit<ShadowEntry, 'at'>[] => {
  const out: Omit<ShadowEntry, 'at'>[] = [];
  for (const slice of SLICES) {
    if (!(slice in core)) {
      out.push({ slice, detail: 'not in the core' });
      continue;
    }
    const a = canonical(blob[slice]);
    const b = canonical(core[slice]);
    if (a !== b) out.push({ slice, detail: `blob ${a.slice(0, 200)} | core ${b.slice(0, 200)}` });
  }
  // The core's own queue: the blob's songs (a version's view id as its song) in order.
  const songs = (blob.queue?.queue ?? []).map((id) => id.split(':')[0]);
  const coreSongs = core.coreQueue?.songIds ?? [];
  if (canonical(songs) !== canonical(coreSongs)) {
    out.push({ slice: 'queue_items', detail: `blob ${songs.length} songs | core ${coreSongs.length}` });
  }
  return out;
};

/** Beside any difference: how old the core's copy was, the first thing to know about one. */
export const withLastWrite = (differences: Omit<ShadowEntry, 'at'>[], writtenAt: number | null | undefined) =>
  differences.length === 0
    ? differences
    : [
        ...differences,
        { slice: LAST_WRITE_SLICE, detail: writtenAt ? new Date(writtenAt).toISOString() : 'not recorded' }
      ];

const readLog = (): ShadowEntry[] => {
  try {
    return JSON.parse(localStorage.getItem(SHADOW_LOG_KEY) ?? '[]') as ShadowEntry[];
  } catch {
    return [];
  }
};

const appendLog = (entries: Omit<ShadowEntry, 'at'>[]) => {
  if (entries.length === 0) return;
  const at = Date.now();
  try {
    const log = [...readLog(), ...entries.map((e) => ({ ...e, at }))].slice(-LOG_LIMIT);
    localStorage.setItem(SHADOW_LOG_KEY, JSON.stringify(log));
  } catch {
    /* a full or blocked storage: the console still has it */
  }
  for (const entry of entries) console.warn(`[persist shadow] ${entry.slice}: ${entry.detail}`);
};

export interface QueueCompositionSnapshot {
  ids: string[];
  queueType: string | undefined;
  queueId: string | undefined;
  queueBeforeShuffle: number[] | undefined;
  /** Canonical JSON of any unknown extra properties on Queue (treated conservatively as composition). */
  extraJson: string;
}

const KNOWN_QUEUE_KEYS = new Set([
  'currentSongIndex',
  'queue',
  'queueType',
  'queueId',
  'queueBeforeShuffle'
]);

/** Captures an immutable snapshot of queue composition (everything except `currentSongIndex`). */
export const snapshotQueueComposition = (queue: Queue | undefined | null): QueueCompositionSnapshot => {
  const raw = (queue ?? {}) as unknown as Record<string, unknown>;
  const ids = Array.isArray(queue?.queue) ? [...queue.queue] : [];
  const queueBeforeShuffle = Array.isArray(queue?.queueBeforeShuffle)
    ? [...queue.queueBeforeShuffle]
    : undefined;
  const extraEntries: [string, unknown][] = [];
  for (const key of Object.keys(raw).sort()) {
    if (!KNOWN_QUEUE_KEYS.has(key) && raw[key] !== undefined) {
      extraEntries.push([key, raw[key]]);
    }
  }
  return {
    ids,
    queueType: queue?.queueType,
    queueId: queue?.queueId,
    queueBeforeShuffle,
    extraJson: extraEntries.length === 0 ? '' : canonical(Object.fromEntries(extraEntries))
  };
};

/** Exact structural comparison of two queue compositions without stringifying the full ID array. */
export const isSameQueueComposition = (
  a: QueueCompositionSnapshot,
  b: QueueCompositionSnapshot
): boolean => {
  if (a.queueType !== b.queueType || a.queueId !== b.queueId || a.extraJson !== b.extraJson) {
    return false;
  }
  if (a.ids.length !== b.ids.length) return false;
  const aShuf = a.queueBeforeShuffle;
  const bShuf = b.queueBeforeShuffle;
  if ((aShuf === undefined) !== (bShuf === undefined)) return false;
  if (aShuf && bShuf) {
    if (aShuf.length !== bShuf.length) return false;
    for (let i = 0; i < aShuf.length; i += 1) {
      if (aShuf[i] !== bShuf[i]) return false;
    }
  }
  for (let i = 0; i < a.ids.length; i += 1) {
    if (a.ids[i] !== b.ids[i]) return false;
  }
  return true;
};

interface ConfirmedQueueState {
  rev: string;
  composition: QueueCompositionSnapshot;
  index: number | null;
}

const confirmedNonQueue = new Map<string, string>();
let confirmedQueue: ConfirmedQueueState | null = null;
let inFlight: Promise<void> | null = null;
let dirty = false;
let timer: ReturnType<typeof setTimeout> | undefined;
let writeFailureLogged = false;

/** Test-only reset of module-level persistence shadow state. */
export const resetPersistShadowForTest = () => {
  if (timer) clearTimeout(timer);
  timer = undefined;
  confirmedNonQueue.clear();
  confirmedQueue = null;
  inFlight = null;
  dirty = false;
  writeFailureLogged = false;
  started = false;
};

const logWriteFailureOnce = (error: unknown) => {
  console.warn('[persist shadow] write failed', error);
  if (!writeFailureLogged) {
    writeFailureLogged = true;
    appendLog([{ slice: 'write failed', detail: String(error).slice(0, 200) }]);
  }
};

const readLocalKey = (key: string): string | null => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};

/** Performs one serialized write step against the latest consistent snapshot in `store`. */
const writeSinglePass = async (): Promise<'idle' | 'written' | 'needs_full' | 'failed'> => {
  // Capture one consistent pair (queue + playback + all slices) from a single store state.
  const storage = store.state.localStorage;
  const changedNonQueue: Record<string, string> = {};
  for (const slice of SLICES) {
    if (slice === 'queue') continue;
    const text = JSON.stringify(storage[slice]) ?? 'null';
    if (confirmedNonQueue.get(slice) !== text) {
      changedNonQueue[slice] = text;
    }
  }
  // The view's own keys go with the slices, as their text; one not written yet stays out.
  for (const key of LOCAL_KEYS) {
    const text = readLocalKey(key);
    if (text !== null && confirmedNonQueue.get(key) !== text) changedNonQueue[key] = text;
  }

  const queue = storage.queue;
  const currentComp = snapshotQueueComposition(queue);
  const currentIndex = queue?.currentSongIndex ?? null;
  const compositionChanged =
    confirmedQueue === null || !isSameQueueComposition(confirmedQueue.composition, currentComp);
  const indexChanged = confirmedQueue !== null && confirmedQueue.index !== currentIndex;
  const playbackChanged = 'playback' in changedNonQueue;

  if (compositionChanged) {
    const queueText = JSON.stringify(queue) ?? 'null';
    const playbackText = changedNonQueue.playback ?? JSON.stringify(storage.playback) ?? 'null';
    const slices: Record<string, string> = {
      ...changedNonQueue,
      queue: queueText,
      playback: playbackText
    };
    try {
      const res = await ipc('persist_queue_full', { slices });
      confirmedQueue = { rev: res.queueRev, composition: currentComp, index: currentIndex };
      for (const [slice, text] of Object.entries(slices)) {
        if (slice !== 'queue') confirmedNonQueue.set(slice, text);
      }
      return 'written';
    } catch (error) {
      logWriteFailureOnce(error);
      return 'failed';
    }
  }

  const baseConfirmed = confirmedQueue;
  if (baseConfirmed && (indexChanged || playbackChanged)) {
    const extraSlices: Record<string, string> = {};
    for (const [slice, text] of Object.entries(changedNonQueue)) {
      if (slice !== 'playback') extraSlices[slice] = text;
    }
    const currentSongId =
      currentIndex !== null && currentIndex >= 0 && currentIndex < currentComp.ids.length
        ? currentComp.ids[currentIndex]
        : null;
    try {
      const res = await ipc('persist_queue_position', {
        checkpoint: {
          queueRev: baseConfirmed.rev,
          currentSongIndex: currentIndex,
          currentSongId,
          playback: playbackChanged ? changedNonQueue.playback : null,
          extraSlices
        }
      });
      if (res.ok) {
        confirmedQueue = { ...baseConfirmed, index: currentIndex };
        for (const [slice, text] of Object.entries(changedNonQueue)) {
          confirmedNonQueue.set(slice, text);
        }
        return 'written';
      }
      if (res.needsFull) {
        confirmedQueue = null;
        return 'needs_full';
      }
      return 'failed';
    } catch (error) {
      logWriteFailureOnce(error);
      return 'failed';
    }
  }

  if (Object.keys(changedNonQueue).length > 0) {
    try {
      await ipc('persist_write', { slices: changedNonQueue });
      for (const [slice, text] of Object.entries(changedNonQueue)) {
        confirmedNonQueue.set(slice, text);
      }
      return 'written';
    } catch (error) {
      logWriteFailureOnce(error);
      return 'failed';
    }
  }

  return 'idle';
};

/**
 * Serialized drain loop: at most one IPC write in flight at a time.
 * While a write is running, new store changes set `dirty = true` and are sent once the current
 * write confirms (discarding intermediate stale positions and preserving the newest snapshot).
 */
export const writeNow = (): Promise<void> => {
  if (timer) clearTimeout(timer);
  timer = undefined;
  dirty = true;
  if (inFlight) return inFlight;

  const run = (async () => {
    let needsFullRetries = 0;
    let failedNewSnapshotRetries = 0;
    while (dirty) {
      dirty = false;
      const outcome = await writeSinglePass();
      if (outcome === 'needs_full') {
        if (needsFullRetries < 1) {
          needsFullRetries += 1;
          dirty = true;
          continue;
        }
        break;
      }
      if (outcome === 'failed') {
        // If a newer snapshot arrived while the failed request was in flight, try it once.
        if (dirty && failedNewSnapshotRetries < 1) {
          failedNewSnapshotRetries += 1;
          continue;
        }
        dirty = false;
        break;
      }
      needsFullRetries = 0;
      failedNewSnapshotRetries = 0;
    }
  })().finally(() => {
    inFlight = null;
  });

  inFlight = run;
  return run;
};

/** ...a moment after the last change. */
const scheduleWrite = () => {
  dirty = true;
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => void writeNow(), WRITE_DELAY_MS);
};

/** Flushes pending state on quit with a bounded wait; never pretends a timeout succeeded. */
export const flushPersistShadow = async (timeoutMs = FLUSH_TIMEOUT_MS): Promise<boolean> => {
  let timedOut = false;
  let timerId: ReturnType<typeof setTimeout> | undefined;
  try {
    await Promise.race([
      writeNow(),
      new Promise<void>((resolve) => {
        timerId = setTimeout(() => {
          timedOut = true;
          console.warn(`[persist shadow] flush timed out after ${timeoutMs}ms`);
          resolve();
        }, timeoutMs);
      })
    ]);
    return !timedOut;
  } finally {
    if (timerId !== undefined) clearTimeout(timerId);
  }
};

/**
 * Whether the core's copy is newer than the blob: someone other than this view (the native build)
 * wrote it last. A core 3.0.5 wrote records no writer and counts as this view's.
 */
export const isCoreNewer = (writtenBy: string | null | undefined) => !!writtenBy && writtenBy !== 'web';

/**
 * What the core restores at a start (the switch, on): every slice the blob the last session left
 * does not have - all of them when the webview's storage was cleared. Where both have a slice the
 * blob's stays: it is written at once on every change and the core's a moment later, so the blob
 * is never the older; a difference between them is logged, not taken. A core someone else wrote
 * since (`coreIsNewer`) gives every slice it has.
 */
export const slicesToRestore = (
  loadedText: string | null,
  core: CoreSlices,
  coreIsNewer = false
): Partial<LocalStorage> => {
  let loaded: Partial<LocalStorage> | null = null;
  try {
    loaded = loadedText ? (JSON.parse(loadedText) as Partial<LocalStorage>) : null;
  } catch {
    loaded = null;
  }
  const out: Partial<LocalStorage> = {};
  for (const slice of SLICES) {
    if (!(slice in core)) continue;
    if (coreIsNewer || !loaded || loaded[slice] === undefined || loaded[slice] === null) Object.assign(out, { [slice]: core[slice] });
  }
  return out;
};

/** The view's own keys the core restores, by the same rule: what this view lacks, or all if newer. */
export const localKeysToRestore = (
  coreLocal: Record<string, string> | undefined,
  coreIsNewer: boolean,
  current: (key: string) => string | null
): Record<string, string> => {
  const out: Record<string, string> = {};
  for (const key of LOCAL_KEYS) {
    const text = coreLocal?.[key];
    if (text !== undefined && (coreIsNewer || current(key) === null)) out[key] = text;
  }
  return out;
};

let started = false;

/** Set before the restore's reload, for the rest of the window's session. */
const RELOADED_KEY = 'nemora.persist.reloadedFromCore';
const reloadedThisSession = () => {
  try {
    return sessionStorage.getItem(RELOADED_KEY) !== null;
  } catch {
    return true;
  }
};
const markReloaded = () => {
  try {
    sessionStorage.setItem(RELOADED_KEY, '1');
  } catch {
    /* without a session storage `reloadedThisSession` says yes, and there is no reload */
  }
};

/**
 * Compares the core's copy with the blob the view started from, then writes every change. With
 * the switch on (the default), the core restores what the blob does not have, and everything when
 * the native build wrote it since (`slicesToRestore`, `localKeysToRestore`).
 */
export const startPersistShadow = async (): Promise<void> => {
  if (started) return;
  started = true;
  let blob: LocalStorage = store.state.localStorage;
  try {
    if (LOADED_LOCAL_STORAGE_TEXT) blob = JSON.parse(LOADED_LOCAL_STORAGE_TEXT) as LocalStorage;
  } catch {
    /* an unreadable blob: the store's state, which the app started from */
  }
  try {
    const persisted = await ipc('persist_read');
    const core: CoreSlices = { coreQueue: persisted.coreQueue };
    for (const slice of SLICES) {
      const text = persisted.slices[slice];
      if (text !== undefined) Object.assign(core, { [slice]: JSON.parse(text) as unknown });
    }
    // The first start with the shadow: the core has nothing yet, which is no difference.
    const known = SLICES.some((slice) => slice in core);
    const coreIsNewer = isCoreNewer(persisted.writtenBy);
    // With no blob from the last session there is nothing to compare: the store holds defaults.
    // A core the native build wrote since differs by design: that is no fault to log.
    if (known && LOADED_LOCAL_STORAGE_TEXT && !coreIsNewer) {
      appendLog(withLastWrite(compareSlices(blob, core), persisted.writtenAt));
    }
    if (known && localStorage.getItem(READ_FROM_CORE_KEY) !== '0') {
      const fromCore = slicesToRestore(LOADED_LOCAL_STORAGE_TEXT, core, coreIsNewer);
      const localFromCore = localKeysToRestore(persisted.local, coreIsNewer, readLocalKey);
      for (const [key, text] of Object.entries(localFromCore)) {
        try {
          localStorage.setItem(key, text);
        } catch {
          /* a full or blocked storage: the key keeps what it had */
        }
      }
      const restored = [...Object.keys(fromCore), ...Object.keys(localFromCore)];
      if (restored.length > 0) {
        const by = coreIsNewer ? ` (written by ${persisted.writtenBy})` : '';
        console.info(`[persist] restored from the core${by}: ${restored.join(', ')}`);
        if (Object.keys(fromCore).length > 0) {
          dispatch({ type: 'UPDATE_LOCAL_STORAGE', data: { ...store.state.localStorage, ...fromCore } });
        }
        // The whole blob was gone, or the core is newer: start again from the restored state
        // (written by the store at once), so the queue, the player and the sound come up as they
        // were. What the start has changed since (it tidies the queue) goes to the core first, as
        // this view's write: the next start finds them equal. Should that write fail, the core
        // still names the other writer; one reload a session keeps that from looping.
        if ((!LOADED_LOCAL_STORAGE_TEXT || coreIsNewer) && !reloadedThisSession()) {
          markReloaded();
          await writeNow();
          window.location.reload();
          return;
        }
      }
    }
  } catch (error) {
    console.warn('[persist shadow] read failed', error);
  }
  store.subscribe(scheduleWrite);
  window.addEventListener(LOCAL_KEY_CHANGED, scheduleWrite);
  // A change in the last moment before a quit, a reload or a relaunch (the app writes playback
  // as it quits) is written before it goes; a window torn down otherwise, as it goes.
  registerFlush(() => flushPersistShadow(FLUSH_TIMEOUT_MS).then(() => undefined));
  window.addEventListener('pagehide', () => void writeNow());
  scheduleWrite();
};
