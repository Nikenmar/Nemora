// Stands in for `@platform/ipc`: the oracle answers the engine's commands itself.
export type IpcArgs<_Name extends string> = { gains: number[] };
type Answer = (name: string, args?: Record<string, unknown>) => unknown;

let answer: Answer = () => undefined;
export const answerWith = (next: Answer) => {
  answer = next;
};
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export const ipc = async (name: string, args?: Record<string, unknown>): Promise<any> => answer(name, args);
