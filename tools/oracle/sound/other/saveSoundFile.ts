// Stands in for `other/saveSoundFile.ts`: it asks where, and the core renders the file.
export const saved: unknown[][] = [];
export const saveSoundAsFile = async (songId: string, title: string, name: string, format: string, ..._rest: unknown[]) => {
  saved.push([songId, title, name, format]);
};
