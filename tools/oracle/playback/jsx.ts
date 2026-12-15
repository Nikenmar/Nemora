// Stands in for `react/jsx-runtime`: an element is its type and its props.
export const jsx = (type: unknown, props: unknown) => ({ type, props });
export const jsxs = jsx;
