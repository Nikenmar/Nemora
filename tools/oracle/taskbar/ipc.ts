export const calls: { name: string; payload: unknown }[] = [];

export const ipc = async (name: string, payload: unknown): Promise<null> => {
  calls.push({ name, payload });
  return null;
};
