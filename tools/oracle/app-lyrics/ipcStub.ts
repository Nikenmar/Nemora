export type IpcCall = {
  command: string;
  args: Record<string, unknown>;
};

type IpcHandler = (command: string, args: Record<string, unknown>) => Promise<unknown> | unknown;

let handler: IpcHandler = () => {
  throw new Error('ipc stub handler not set');
};

export const recordedIpcCalls: IpcCall[] = [];

export function setIpcHandler(next: IpcHandler): void {
  handler = next;
  recordedIpcCalls.length = 0;
}

export const ipc = async <T = unknown>(
  command: string,
  args: Record<string, unknown> = {}
): Promise<T> => {
  recordedIpcCalls.push({ command, args });
  return (await handler(command, args)) as T;
};
