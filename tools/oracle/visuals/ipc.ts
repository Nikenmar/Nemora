export const calls: string[] = [];
export let answer: number[] | null;
export const set = (bytes: number[] | null) => { answer = bytes; };
export const ipc = async (_name: string, {songId}: {songId: string}) => {
  calls.push(songId);
  if (!answer) throw new Error('decode failed');
  return Uint8Array.from(answer).buffer;
};
