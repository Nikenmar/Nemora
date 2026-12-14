/**
 * The view's own `localStorage` keys that the core keeps beside the slices (`persist.rs`,
 * `LOCAL_KEYS`, as `view.local.<key>`): the playback sound, the headphone correction and the resume
 * point. The native build reads and writes them there; the persistence writes them with the slices
 * and restores them at a start (`persistShadow.ts`).
 */
export const LOCAL_KEYS = ['nemora.sound', 'nemora.correction', 'nemora.resumePosition'] as const;

/** The window event the persistence listens to. */
export const LOCAL_KEY_CHANGED = 'nemora:local-key-changed';

/** Tells the persistence that one of `LOCAL_KEYS` was just written. */
export const localKeyChanged = () => {
  try {
    window.dispatchEvent(new Event(LOCAL_KEY_CHANGED));
  } catch {
    /* no window (tests): nothing listens */
  }
};
