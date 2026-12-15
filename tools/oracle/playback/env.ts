// The oracle's clock and the parts of a browser the view's playback touches. Imported first: the
// view's modules read some of it as they load.

// ----- time ----------------------------------------------------------------------------------------
export const clock = { now: 1000 };
/** 2023-11-14T22:13:20Z, the wall clock's start. */
const EPOCH = 1_700_000_000_000;
let timers: { id: number; at: number; run: () => void }[] = [];
let lastTimer = 0;
const settle = () => new Promise<void>((resolve) => setImmediate(resolve));
Object.defineProperty(globalThis, 'performance', { value: { now: () => clock.now } });
Date.now = () => EPOCH + clock.now;
Date.prototype.getTimezoneOffset = () => -120;
globalThis.setTimeout = ((run: () => void, delay = 0) => {
  timers.push({ id: (lastTimer += 1), at: clock.now + delay, run });
  return lastTimer;
}) as never;
globalThis.clearTimeout = ((id: number) => {
  timers = timers.filter((timer) => timer.id !== id);
}) as never;
export const passTo = async (until: number) => {
  await settle();
  for (;;) {
    const at = Math.min(...timers.map((timer) => timer.at));
    if (!(at <= until)) break;
    const [timer] = timers.splice(
      timers.findIndex((t) => t.at === at),
      1
    );
    clock.now = Math.max(clock.now, timer.at);
    timer.run();
    await settle();
  }
  clock.now = until;
};

// ----- the browser ---------------------------------------------------------------------------------
// `toggleSongPlayback` asks for play twice; the second refusal is nobody's.
process.on('unhandledRejection', () => undefined);
for (const name of ['log', 'debug', 'error', 'warn'] as const) console[name] = () => undefined;

const kept = new Map<string, string>();
export const texts = { written: (_key: string, _text: string): void => undefined };
export const fresh = (api: unknown, saved: Record<string, string | null>) => {
  timers = [];
  kept.clear();
  for (const [key, text] of Object.entries(saved)) if (text !== null) kept.set(key, text);
  Object.assign(globalThis, {
    window: Object.assign(new EventTarget(), { api }),
    document: Object.assign(new EventTarget(), { title: '' })
  });
};
Object.assign(globalThis, {
  localStorage: {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, text: string) => {
      kept.set(key, text);
      texts.written(key, text);
    }
  }
});
fresh({}, {});
