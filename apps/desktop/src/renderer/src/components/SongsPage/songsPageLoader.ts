export const SONGS_PAGE_SIZE = 50;
export const SONGS_MAX_CACHED_PAGES = 8;
export const SONGS_MAX_CONCURRENT = 2;
export const SONGS_MAX_REVISION_RETRIES = 2;

export type SongsPageStatus = 'initial' | 'ready' | 'error';

export interface SongsPageSnapshot {
  status: SongsPageStatus;
  /** Valid once `status === 'ready'`. Never treated as empty library while `status === 'initial'`. */
  total: number;
  revision: number | null;
  generation: number;
  pageSize: number;
  pages: ReadonlyMap<number, AudioInfo[]>;
  pageErrors: ReadonlyMap<number, string>;
  initialError: string | null;
  visibleRange: { startIndex: number; endIndex: number };
  activeRequests: number;
}

export interface SongsPageLoaderApi {
  getAllSongs: (
    sortType?: SongSortTypes,
    filterType?: SongFilterTypes,
    paginatingData?: PaginatingData
  ) => Promise<PaginatedResult<AudioInfo, SongSortTypes>>;
  getSongKeys: (
    sortType?: SongSortTypes,
    filterType?: SongFilterTypes,
    paginatingData?: PaginatingData
  ) => Promise<OrderedSongKeys>;
}

export interface SongsPageLoaderOptions {
  pageSize?: number;
  maxCachedPages?: number;
  maxConcurrent?: number;
  maxRevisionRetries?: number;
  /** Prefetch 1 adjacent page in the scroll direction after initial ready load. */
  prefetchAhead?: boolean;
}

type Listener = () => void;

const toErrorMessage = (error: unknown): string =>
  error instanceof Error ? error.message : String(error ?? 'Unknown error');

/**
 * Page-windowed loader for `SongsPage`:
 * - Fetches 50-row pages on demand with bounded LRU cache (visible pages protected from eviction).
 * - Caps concurrent page requests, deduplicates by page index, and cancels stale queued jumps.
 * - Tracks local generation (sort/filter/dataUpdate) and server `revision` (detects list drift
 *   across pages and retries cleanly with a strict retry cap).
 * - Caches compact `OrderedSongKeys` on demand for selection and queue operations.
 */
export class SongsPageLoader {
  private readonly api: SongsPageLoaderApi;
  private readonly pageSize: number;
  private readonly maxCachedPages: number;
  private readonly maxConcurrent: number;
  private readonly maxRevisionRetries: number;
  private readonly prefetchAhead: boolean;

  private sortType: SongSortTypes = 'aToZ';
  private filterType: SongFilterTypes = 'notSelected';
  private status: SongsPageStatus = 'initial';
  private total = 0;
  private revision: number | null = null;
  private generation = 0;
  private revisionRetries = 0;
  private requestSeq = 0;
  private disposed = false;

  private pages = new Map<number, AudioInfo[]>();
  private lruOrder: number[] = [];
  private pageErrors = new Map<number, string>();
  private initialError: string | null = null;
  private inFlight = new Map<number, number>(); // pageIndex -> requestSeq
  private queuedPages: number[] = [];
  private visibleRange = { startIndex: 0, endIndex: 0 };
  private lastScrollStart = 0;
  private pendingDataRefresh = false;

  private cachedKeys: { generation: number; revision: number | null; keys: OrderedSongKeys } | null = null;
  private keysInFlight: { generation: number; promise: Promise<OrderedSongKeys> } | null = null;

  private listeners = new Set<Listener>();
  private snapshot: SongsPageSnapshot;

  constructor(api: SongsPageLoaderApi, options: SongsPageLoaderOptions = {}) {
    this.api = api;
    this.pageSize = options.pageSize ?? SONGS_PAGE_SIZE;
    this.maxCachedPages = options.maxCachedPages ?? SONGS_MAX_CACHED_PAGES;
    this.maxConcurrent = options.maxConcurrent ?? SONGS_MAX_CONCURRENT;
    this.maxRevisionRetries = options.maxRevisionRetries ?? SONGS_MAX_REVISION_RETRIES;
    this.prefetchAhead = options.prefetchAhead ?? true;
    this.snapshot = this.buildSnapshot();
  }

  subscribe = (listener: Listener): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): SongsPageSnapshot => this.snapshot;

  getRow(index: number): AudioInfo | undefined {
    if (index < 0) return undefined;
    const pageIndex = Math.floor(index / this.pageSize);
    const page = this.pages.get(pageIndex);
    if (!page) return undefined;
    return page[index - pageIndex * this.pageSize];
  }

  getPageIndex(rowIndex: number): number {
    return Math.max(0, Math.floor(rowIndex / this.pageSize));
  }

  getCurrentGeneration(): number {
    return this.generation;
  }

  /**
   * Starts a fresh query for `(sortType, filterType)` anchored near `initialTopIndex`.
   * Restoring a far scroll offset requests ONLY that target page without walking intermediate pages.
   */
  reset(sortType: SongSortTypes, filterType: SongFilterTypes, initialTopIndex = 0): void {
    if (this.disposed) return;
    this.sortType = sortType;
    this.filterType = filterType;
    this.generation += 1;
    this.revision = null;
    this.revisionRetries = 0;
    this.status = 'initial';
    this.total = 0;
    this.initialError = null;
    this.pages.clear();
    this.lruOrder = [];
    this.pageErrors.clear();
    this.inFlight.clear();
    this.queuedPages = [];
    this.pendingDataRefresh = false;
    this.cachedKeys = null;
    this.keysInFlight = null;

    const safeStart = Math.max(0, Math.floor(initialTopIndex));
    this.visibleRange = { startIndex: safeStart, endIndex: safeStart };
    this.lastScrollStart = safeStart;

    const firstPage = Math.floor(safeStart / this.pageSize);
    this.enqueuePages([firstPage], true);
    this.emit();
    this.pump();
  }

  /**
   * Invalidates cached pages and keys after a relevant S4 data update while keeping the current
   * scroll region anchored. Coalesces bursts arriving while a fetch is already in flight into at
   * most one follow-up refresh while marking the in-flight response stale.
   */
  refreshForDataUpdate(): void {
    if (this.disposed) return;
    if (this.inFlight.size > 0) {
      this.generation += 1;
      this.cachedKeys = null;
      this.keysInFlight = null;
      this.queuedPages = [];
      this.pendingDataRefresh = true;
      return;
    }
    this.pendingDataRefresh = false;
    const prevVisible = { ...this.visibleRange };
    const hadReady = this.status === 'ready';
    this.generation += 1;
    this.revision = null;
    this.revisionRetries = 0;
    this.initialError = null;
    this.pages.clear();
    this.lruOrder = [];
    this.pageErrors.clear();
    this.queuedPages = [];
    this.cachedKeys = null;
    this.keysInFlight = null;
    if (!hadReady) {
      this.status = 'initial';
      this.total = 0;
    }

    const pagesToLoad = this.visiblePageIndices(prevVisible.startIndex, prevVisible.endIndex, false);
    this.enqueuePages(pagesToLoad, true);
    this.emit();
    this.pump();
  }

  /**
   * Updates the visible inclusive `[startIndex, endIndex]` from the virtualizer.
   * Prioritizes visible pages, cancels stale queued jumps, and never auto-retries errored pages.
   */
  setVisibleRange(startIndex: number, endIndex: number): void {
    if (this.disposed) return;
    const lo = Math.max(0, Math.floor(startIndex));
    const hi = Math.max(lo, Math.floor(endIndex));
    const direction = lo < this.lastScrollStart ? -1 : 1;
    this.lastScrollStart = lo;
    this.visibleRange = { startIndex: lo, endIndex: hi };

    if (this.status === 'ready' && this.total === 0) return;

    const visiblePages = this.visiblePageIndices(lo, hi, this.status === 'ready');
    for (const p of visiblePages) this.touchLru(p);

    const wanted: number[] = [...visiblePages];
    if (this.prefetchAhead && this.status === 'ready' && this.total > 0 && visiblePages.length > 0) {
      const maxPage = Math.floor((this.total - 1) / this.pageSize);
      const nextPrefetch =
        direction >= 0 ? visiblePages[visiblePages.length - 1] + 1 : visiblePages[0] - 1;
      if (nextPrefetch >= 0 && nextPrefetch <= maxPage && !wanted.includes(nextPrefetch)) {
        wanted.push(nextPrefetch);
      }
    }

    const wantedSet = new Set(wanted);
    // Drop queued pages outside the new jump target so visible pages take priority immediately.
    this.queuedPages = this.queuedPages.filter((p) => wantedSet.has(p));

    const missing = wanted.filter(
      (p) => !this.pages.has(p) && !this.inFlight.has(p) && !this.pageErrors.has(p)
    );
    if (missing.length > 0) {
      this.enqueuePages(missing, true);
      this.pump();
    }
  }

  retryPage(pageIndex: number): void {
    if (this.disposed) return;
    if (pageIndex < 0) return;
    if (this.status === 'error') {
      this.retryInitial();
      return;
    }
    this.pageErrors.delete(pageIndex);
    this.enqueuePages([pageIndex], true);
    this.emit();
    this.pump();
  }

  retryInitial(): void {
    if (this.disposed) return;
    this.reset(this.sortType, this.filterType, this.visibleRange.startIndex);
  }

  /**
   * Loads (or reuses cached) compact ordered keys for the current `(sortType, filterType)`.
   * Rejects if the loader is disposed or reset to a new generation while the request is in flight.
   */
  ensureKeys(): Promise<OrderedSongKeys> {
    if (this.disposed) return Promise.reject(new Error('SONGS_LOADER_DISPOSED'));
    if (
      this.cachedKeys &&
      this.cachedKeys.generation === this.generation &&
      (this.revision === null || this.cachedKeys.revision === this.revision)
    ) {
      return Promise.resolve(this.cachedKeys.keys);
    }
    if (this.keysInFlight && this.keysInFlight.generation === this.generation) {
      return this.keysInFlight.promise;
    }

    const reqGen = this.generation;
    const promise = this.api
      .getSongKeys(this.sortType, this.filterType)
      .then((keys) => {
        if (this.disposed || reqGen !== this.generation) {
          throw new Error('SONGS_KEYS_STALE');
        }
        // If server revision drifted since our loaded pages, refresh pages to match the new revision
        // while still resolving the fresh keys to the caller.
        if (this.revision !== null && keys.revision !== this.revision) {
          this.handleServerRevisionDrift(keys.revision, keys.total, null, null);
        } else {
          this.revision = keys.revision;
          this.total = keys.total;
        }
        this.cachedKeys = { generation: this.generation, revision: keys.revision, keys };
        return keys;
      })
      .finally(() => {
        if (this.keysInFlight?.promise === promise) {
          this.keysInFlight = null;
        }
      });

    this.keysInFlight = { generation: reqGen, promise };
    return promise;
  }

  dispose(): void {
    this.disposed = true;
    this.generation += 1;
    this.pages.clear();
    this.lruOrder = [];
    this.pageErrors.clear();
    this.inFlight.clear();
    this.queuedPages = [];
    this.cachedKeys = null;
    this.keysInFlight = null;
    this.listeners.clear();
  }

  private visiblePageIndices(lo: number, hi: number, clampToTotal: boolean): number[] {
    if (clampToTotal) {
      if (this.total <= 0) return [];
      const clampedHi = Math.min(hi, this.total - 1);
      const clampedLo = Math.min(lo, clampedHi);
      const first = Math.floor(clampedLo / this.pageSize);
      const last = Math.floor(clampedHi / this.pageSize);
      const out: number[] = [];
      for (let p = first; p <= last; p += 1) out.push(p);
      return out;
    }
    const first = Math.floor(lo / this.pageSize);
    const last = Math.floor(hi / this.pageSize);
    const out: number[] = [];
    for (let p = first; p <= last; p += 1) out.push(p);
    return out;
  }

  private enqueuePages(pages: number[], prioritize: boolean): void {
    const unique = pages.filter((p) => p >= 0 && !this.pages.has(p) && !this.inFlight.has(p));
    if (unique.length === 0) return;
    const set = new Set(unique);
    const rest = this.queuedPages.filter((p) => !set.has(p));
    this.queuedPages = prioritize ? [...unique, ...rest] : [...rest, ...unique];
  }

  private pump(): void {
    if (this.disposed) return;
    let launched = false;
    while (this.inFlight.size < this.maxConcurrent && this.queuedPages.length > 0) {
      const pageIndex = this.queuedPages.shift()!;
      if (this.pages.has(pageIndex) || this.inFlight.has(pageIndex)) continue;

      const start = pageIndex * this.pageSize;
      if (this.status === 'ready' && start >= this.total) continue;
      const end =
        this.status === 'ready'
          ? Math.min(this.total, (pageIndex + 1) * this.pageSize)
          : (pageIndex + 1) * this.pageSize;

      const reqGen = this.generation;
      const reqToken = ++this.requestSeq;
      this.inFlight.set(pageIndex, reqToken);
      launched = true;

      this.api
        .getAllSongs(this.sortType, this.filterType, { start, end })
        .then((res) => {
          if (this.disposed || reqGen !== this.generation) return;
          const rows = Array.isArray(res?.data) ? res.data : [];
          const total = typeof res?.total === 'number' ? res.total : rows.length;
          const serverRev = typeof res?.revision === 'number' ? res.revision : null;

          if (this.revision !== null && serverRev !== null && serverRev !== this.revision) {
            if (this.revisionRetries < this.maxRevisionRetries) {
              this.revisionRetries += 1;
              this.handleServerRevisionDrift(serverRev, total, pageIndex, rows);
              return;
            }
            this.pageErrors.set(pageIndex, 'LIST_REVISION_CHANGED');
            return;
          }

          this.revisionRetries = 0;
          this.revision = serverRev;
          this.total = total;
          this.status = 'ready';
          this.initialError = null;
          this.pageErrors.delete(pageIndex);

          if (total === 0) {
            this.pages.clear();
            this.lruOrder = [];
            this.queuedPages = [];
            return;
          }

          // If a restored scroll offset landed past the end of a shrunken list, clamp to the last page.
          if (start >= total) {
            const lastIndex = total - 1;
            const lastPage = Math.floor(lastIndex / this.pageSize);
            this.visibleRange = { startIndex: Math.max(0, lastIndex - 10), endIndex: lastIndex };
            this.enqueuePages([lastPage], true);
            return;
          }

          this.pages.set(pageIndex, rows);
          this.touchLru(pageIndex);
          this.evictIfNeeded();
        })
        .catch((err) => {
          if (this.disposed || reqGen !== this.generation) return;
          const msg = toErrorMessage(err);
          if (this.status === 'initial') {
            this.status = 'error';
            this.initialError = msg;
          } else {
            this.pageErrors.set(pageIndex, msg);
          }
        })
        .finally(() => {
          // Only clear the in-flight entry if this exact request still owns that page slot.
          if (this.inFlight.get(pageIndex) === reqToken) {
            this.inFlight.delete(pageIndex);
          }
          if (!this.disposed) {
            if (this.pendingDataRefresh && this.inFlight.size === 0) {
              this.refreshForDataUpdate();
              return;
            }
            this.emit();
            this.pump();
          }
        });
    }
    if (launched) this.emit();
  }

  private handleServerRevisionDrift(
    newRevision: number,
    newTotal: number,
    alreadyLoadedPage: number | null,
    alreadyLoadedRows: AudioInfo[] | null
  ): void {
    this.generation += 1;
    this.revision = newRevision;
    this.total = newTotal;
    this.status = 'ready';
    this.initialError = null;
    this.pages.clear();
    this.lruOrder = [];
    this.pageErrors.clear();
    this.inFlight.clear();
    this.queuedPages = [];
    this.cachedKeys = null;
    this.keysInFlight = null;

    if (
      alreadyLoadedPage !== null &&
      alreadyLoadedRows !== null &&
      alreadyLoadedPage * this.pageSize < newTotal
    ) {
      this.pages.set(alreadyLoadedPage, alreadyLoadedRows);
      this.touchLru(alreadyLoadedPage);
    }

    if (newTotal > 0) {
      const visiblePages = this.visiblePageIndices(
        this.visibleRange.startIndex,
        this.visibleRange.endIndex,
        true
      );
      this.enqueuePages(visiblePages, true);
    }
    this.emit();
    this.pump();
  }

  private touchLru(pageIndex: number): void {
    const idx = this.lruOrder.indexOf(pageIndex);
    if (idx >= 0) this.lruOrder.splice(idx, 1);
    this.lruOrder.push(pageIndex);
  }

  private evictIfNeeded(): void {
    if (this.pages.size <= this.maxCachedPages) return;
    const protectedPages = new Set(
      this.visiblePageIndices(this.visibleRange.startIndex, this.visibleRange.endIndex, true)
    );
    let i = 0;
    while (this.pages.size > this.maxCachedPages && i < this.lruOrder.length) {
      const candidate = this.lruOrder[i];
      if (protectedPages.has(candidate)) {
        i += 1;
        continue;
      }
      this.lruOrder.splice(i, 1);
      this.pages.delete(candidate);
    }
  }

  private buildSnapshot(): SongsPageSnapshot {
    return {
      status: this.status,
      total: this.total,
      revision: this.revision,
      generation: this.generation,
      pageSize: this.pageSize,
      pages: new Map(this.pages),
      pageErrors: new Map(this.pageErrors),
      initialError: this.initialError,
      visibleRange: { ...this.visibleRange },
      activeRequests: this.inFlight.size
    };
  }

  private emit(): void {
    this.snapshot = this.buildSnapshot();
    for (const listener of this.listeners) listener();
  }
}
