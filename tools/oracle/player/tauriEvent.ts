// Stands in for `@tauri-apps/api/event`: the oracle speaks as the engine.
type Listener = (event: { payload: unknown }) => void;
let listener: Listener = () => undefined;
export const listen = async <_T>(_name: string, next: (event: { payload: never }) => void) => {
  listener = next as Listener;
  return () => undefined;
};
export const tell = (payload: unknown) => listener({ payload });
