import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { ipc, stopWatchingCalls, watchCalls } from '@platform/ipc';
import { waitForFirstContent } from '../src/other/firstContent';

/**
 * The window's first reveal (index.tsx): it is shown only once the first page is finished. These
 * pin what "finished" waits on (other/firstContent.ts), the call count it reads (@platform/ipc),
 * and that the store starts on the page the app opens on rather than moving there after mount.
 */

/** Settles after real timers and frames have had a chance to run. */
const later = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const fast = { deadlineMs: 1000, quietMs: 1, quietFrames: 1 };

describe('@platform/ipc call watch', () => {
  afterEach(() => stopWatchingCalls());

  it('counts calls made while watching until each one settles, and none after stopping', async () => {
    const calls = watchCalls();
    const call = ipc('library_counts');
    expect([...calls.values()]).toEqual(['library_counts']);
    await call;
    await later(0);
    expect(calls.size).toBe(0);

    stopWatchingCalls();
    void ipc('library_counts');
    expect(calls.size).toBe(0);
  });
});

describe('waitForFirstContent', () => {
  let root: HTMLElement;
  const noCalls = new Map<Promise<unknown>, string>();

  beforeEach(() => {
    root = document.createElement('div');
    document.body.append(root);
  });
  afterEach(() => {
    root.remove();
    vi.restoreAllMocks();
  });

  it('ends at once on a page with nothing loading', async () => {
    root.innerHTML = '<main><h1>Songs</h1></main>';
    const report = await waitForFirstContent(root, noCalls, fast);
    expect(report.endedBy).toBe('finished');
    expect(report.waitedFor).toEqual([]);
  });

  it.each([
    ['the logo screen', '<div class="preloader"></div>'],
    ["a page's loading placeholder", '<div role="status"></div>'],
    ['a list whose rows are not drawn yet', '<div aria-busy="true"></div>']
  ])('waits while %s is on screen', async (_name, html) => {
    root.innerHTML = html;
    let done = false;
    const wait = waitForFirstContent(root, noCalls, fast).then((report) => {
      done = true;
      return report;
    });
    await later(60);
    expect(done).toBe(false);

    root.innerHTML = '<main>rows</main>';
    const report = await wait;
    expect(report.endedBy).toBe('finished');
    expect(report.waitedFor.length).toBeGreaterThan(0);
  });

  it('notices a list turning busy and then drawn through its attribute alone', async () => {
    root.innerHTML = '<div class="list"></div>';
    const list = root.firstElementChild as HTMLElement;
    list.setAttribute('aria-busy', 'true');
    let done = false;
    const wait = waitForFirstContent(root, noCalls, fast).then(() => (done = true));
    await later(60);
    expect(done).toBe(false);
    list.removeAttribute('aria-busy');
    await wait;
    expect(done).toBe(true);
  });

  it('waits for the calls made since the render to answer, and names them', async () => {
    let answer!: () => void;
    const call = new Promise<void>((resolve) => (answer = resolve));
    const calls = new Map<Promise<unknown>, string>([[call, 'library_songs']]);
    void call.then(() => calls.delete(call));

    let done = false;
    const wait = waitForFirstContent(root, calls, fast).then((report) => {
      done = true;
      return report;
    });
    await later(60);
    expect(done).toBe(false);

    answer();
    const report = await wait;
    expect(report.endedBy).toBe('finished');
    expect(report.waitedFor.map((entry) => entry.on)).toContain('calls library_songs');
  });

  it('shows the page as it is at the deadline when something never finishes', async () => {
    root.innerHTML = '<div role="status"></div>';
    const report = await waitForFirstContent(root, noCalls, { ...fast, deadlineMs: 80 });
    expect(report.endedBy).toBe('deadline');
  });

  it('skips entry animations to their end instead of waiting, and leaves endless ones alone', async () => {
    const animation = (endTime: number) => ({
      playState: 'running',
      effect: { getComputedTiming: () => ({ endTime }) },
      animationName: endTime === Infinity ? 'spin' : 'appearFromBottom',
      finish: vi.fn()
    });
    const entry = animation(200);
    const spinner = animation(Infinity);
    (document as unknown as { getAnimations: () => unknown[] }).getAnimations = () => [entry, spinner];
    try {
      const report = await waitForFirstContent(root, noCalls, fast);
      expect(report.endedBy).toBe('finished');
      expect(entry.finish).toHaveBeenCalledTimes(1);
      expect(spinner.finish).not.toHaveBeenCalled();
      expect(report.waitedFor.map((item) => item.on)).toContain('finished animations appearFromBottom');
    } finally {
      delete (document as unknown as { getAnimations?: unknown }).getAnimations;
    }
  });
});

describe('the page the app starts on', () => {
  it('is the stored default page from the first state, not Home with a move after mount', async () => {
    // In the app's order: store.ts first, which pulls in the reducer through the storage helpers.
    await import('../src/store');
    const { LOCAL_STORAGE_DEFAULT_TEMPLATE } = await import('../src/other/appReducer');
    const stored = {
      ...LOCAL_STORAGE_DEFAULT_TEMPLATE,
      preferences: { ...LOCAL_STORAGE_DEFAULT_TEMPLATE.preferences, defaultPageOnStartUp: 'Songs' }
    };
    localStorage.setItem('localStorage', JSON.stringify(stored));
    vi.resetModules();
    try {
      const { store } = await import('../src/store');
      const { DEFAULT_REDUCER_DATA } = await import('../src/other/appReducer');
      expect(store.state.currentlyActivePage.pageTitle).toBe('Songs');
      expect(DEFAULT_REDUCER_DATA.currentlyActivePage.pageTitle).toBe('Songs');
      expect(DEFAULT_REDUCER_DATA.navigationHistory.history).toEqual([
        { pageTitle: 'Songs', data: undefined }
      ]);
    } finally {
      localStorage.removeItem('localStorage');
      vi.resetModules();
    }
  });
});
