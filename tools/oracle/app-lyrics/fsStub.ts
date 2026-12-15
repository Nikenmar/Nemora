export type WrittenFile = {
  path: string;
  contents: string;
};

export const writtenFiles: WrittenFile[] = [];

let failNextWrite: string | null = null;

export function resetWrittenFiles(): void {
  writtenFiles.length = 0;
  failNextWrite = null;
}

export function setFailNextWrite(message: string | null): void {
  failNextWrite = message;
}

export async function writeTextFile(path: string, contents: string): Promise<void> {
  if (failNextWrite !== null) {
    const msg = failNextWrite;
    failNextWrite = null;
    throw new Error(msg);
  }
  writtenFiles.push({ path, contents });
}
