// Stands in for React: a hook called once, outside a component. Its effects only listen to the DOM.
export const useCallback = <T>(callback: T): T => callback;
export const useEffect = () => undefined;
