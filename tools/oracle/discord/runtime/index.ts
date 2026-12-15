export const calls: { op: string; activity?: unknown }[] = [];

const runtime = {
  enableDiscordRPC: false,
  getUserData() {
    return { preferences: { enableDiscordRPC: this.enableDiscordRPC } };
  },
  async setDiscordActivity(activity: unknown) {
    calls.push({ op: 'setActivity', activity });
  },
  async disconnectDiscord() {
    calls.push({ op: 'disconnect' });
  },
  saveEnableDiscordRPC(enabled: boolean) {
    this.enableDiscordRPC = enabled;
    // Matches apps/desktop/src/platform/runtime/index.ts:288-290.
    if (enabled === false) {
      void this.disconnectDiscord().catch(() => undefined);
    }
  },
  saveUserData() {
    return undefined;
  },
  async toggleLikeSongs() {
    return undefined;
  }
};

export const getRuntime = () => runtime;
