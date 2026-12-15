// Unused in the oracle: safeStorage.ts receives Node's scryptSync via setSecretKeyDeriverForTests.
export const ipc = async (): Promise<never> => {
  throw new Error('ipc stub should never be called in the oracle');
};
