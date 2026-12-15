// Stands in for `other/trace.ts`: nothing is measured.
export const startTrace = (_name: string) => ({ step: () => undefined, end: async () => undefined });
