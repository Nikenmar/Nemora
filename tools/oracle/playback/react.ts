// Stands in for React: a component rendered once; its effects run when the oracle says so.
let effects: (() => unknown)[] = [];
export const useCallback = <T>(callback: T): T => callback;
export const useRef = <T>(current?: T) => ({ current });
export const useState = <T>(first: T | (() => T)) => [typeof first === 'function' ? (first as () => T)() : first];
export const useEffect = (effect: () => unknown) => void effects.push(effect);
export const runEffects = () => {
  const run = effects;
  effects = [];
  for (const effect of run) effect();
};
