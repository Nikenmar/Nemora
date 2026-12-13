/**
 * When the first page is finished: what the window waits for before anyone sees it.
 *
 * The window used to be shown two frames after `root.render`, which is before React has even
 * committed: a launch showed a white window, then the shell with the logo, then the page's
 * header, then its rows, about 400 ms of half-built frames in all. Every one of those steps is
 * visible in the DOM or in the command calls, so the page is finished when all of these hold at
 * once:
 *
 * - no loader is on screen: the logo screen (`.preloader`), a page's `role="status"` placeholder,
 *   or a region still `aria-busy` (a list whose rows are known but not drawn yet);
 * - every command call made since the render has answered (`pendingCalls`), since an answer is
 *   what puts the rows in;
 * - the DOM has not changed for `quietMs` and `quietFrames` frames, so the answers have been
 *   rendered, including what is drawn only after a frame has measured it;
 * - the images in view have loaded or failed, and are decoded.
 *
 * Transitions are off until the reveal (`html[data-unrevealed]` in styles.css), and entry
 * animations still running at that point are finished on the spot, so a cover is not caught mid
 * fade-in and a row not mid-rise.
 *
 * It never waits past `deadlineMs`: a page that keeps changing, or a call that never answers,
 * gets the window shown as it is, which is what happened before on every launch.
 */

const LOADING = '.preloader, [role="status"], [aria-busy="true"]';

export interface FirstContentOptions {
  deadlineMs?: number;
  quietMs?: number;
  /** Frames that must also pass without a change: see `arm`. */
  quietFrames?: number;
}

/** What the wait ended on, and each thing it waited for on the way (ms from its start). */
export interface FirstContentReport {
  endedBy: 'finished' | 'deadline';
  ms: number;
  waitedFor: { at: number; on: string }[];
}

const inView = (element: Element): boolean => {
  const box = element.getBoundingClientRect();
  return (
    box.width > 0 &&
    box.height > 0 &&
    box.bottom > 0 &&
    box.right > 0 &&
    box.top < window.innerHeight &&
    box.left < window.innerWidth
  );
};

const settled = (image: HTMLImageElement): Promise<void> =>
  new Promise((resolve) => {
    if (image.complete) return resolve();
    image.addEventListener('load', () => resolve(), { once: true });
    image.addEventListener('error', () => resolve(), { once: true });
  });

const animationName = (animation: Animation): string =>
  (animation as CSSAnimation).animationName ?? (animation as CSSTransition).transitionProperty ?? '?';

/** Transitions and animations that will end by themselves; an endless one (a spinner) never does. */
const endingAnimations = (): Animation[] =>
  (typeof document.getAnimations === 'function' ? document.getAnimations() : []).filter((animation) => {
    if (animation.playState !== 'running') return false;
    const end = animation.effect?.getComputedTiming().endTime;
    return typeof end === 'number' && Number.isFinite(end);
  });

export const waitForFirstContent = (
  root: HTMLElement,
  pendingCalls: ReadonlyMap<Promise<unknown>, string>,
  { deadlineMs = 1500, quietMs = 16, quietFrames = 2 }: FirstContentOptions = {}
): Promise<FirstContentReport> =>
  new Promise((resolve) => {
    const started = performance.now();
    const waitedFor: FirstContentReport['waitedFor'] = [];
    let quiet: ReturnType<typeof setTimeout> | undefined;
    const decoded = new WeakSet<HTMLImageElement>();
    /** Bumped by every change, so a quiet period a change interrupted never reaches `check`. */
    let epoch = 0;
    let finished = false;

    const finish = (endedBy: FirstContentReport['endedBy']): void => {
      if (finished) return;
      finished = true;
      clearTimeout(quiet);
      clearTimeout(deadline);
      observer.disconnect();
      resolve({ endedBy, ms: Math.round(performance.now() - started), waitedFor });
    };
    const deadline = setTimeout(() => finish('deadline'), deadlineMs);
    const note = (on: string): void => {
      waitedFor.push({ at: Math.round(performance.now() - started), on });
    };

    // Quiet is counted in frames as well as in time. A virtualised list draws its rows only once a
    // ResizeObserver has measured its viewport, which happens in a frame, and frames are slow while
    // the app is starting: the songs list's header stood alone for ~120 ms with nothing changing,
    // so a timer alone took that for a finished page.
    const arm = (): void => {
      if (finished) return;
      const mine = ++epoch;
      clearTimeout(quiet);
      quiet = setTimeout(() => {
        let frames = quietFrames;
        const tick = (): void => {
          if (finished || mine !== epoch) return;
          frames -= 1;
          if (frames > 0) requestAnimationFrame(tick);
          else check();
        };
        requestAnimationFrame(tick);
      }, quietMs);
    };

    const after = (on: string, work: Promise<unknown>): void => {
      note(on);
      void work.then(arm, arm);
    };

    const check = (): void => {
      const loader = root.querySelector(LOADING);
      if (loader) {
        note(`loader ${loader.matches('.preloader') ? '.preloader' : loader.matches('[role="status"]') ? '[role=status]' : '[aria-busy]'}`);
        return arm();
      }
      if (pendingCalls.size > 0)
        return after(`calls ${[...pendingCalls.values()].join(',')}`, Promise.allSettled([...pendingCalls.keys()]));
      const visible = [...root.querySelectorAll('img')].filter(inView);
      const loading = visible.filter((image) => !image.complete);
      if (loading.length > 0) return after(`images ${loading.length}`, Promise.all(loading.map(settled)));
      // Decoded here, so the frame the reveal then waits to be presented (index.tsx) is not held up
      // decoding covers during raster: either way the covers cost their decode before the page is
      // complete, but waited out here the presentation check gets an answer instead of timing out.
      const undecoded = visible.filter((image) => !decoded.has(image));
      if (undecoded.length > 0) {
        for (const image of undecoded) decoded.add(image);
        return after(
          `decode ${undecoded.length}`,
          Promise.allSettled(undecoded.map((image) => image.decode()))
        );
      }
      // Entry animations (a row rising in, a sound tag sliding in) are skipped to their last frame
      // rather than waited out: nobody has seen them start, so the end is all there is to show.
      const animations = endingAnimations();
      if (animations.length > 0) note(`finished animations ${animations.map(animationName).join(',')}`);
      for (const animation of animations) animation.finish();
      finish('finished');
    };

    const observer = new MutationObserver(() => arm());
    observer.observe(root, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: ['aria-busy', 'role']
    });
    arm();
  });
