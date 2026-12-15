const make = (state: unknown) => ({ state, push: () => {}, subscribe(fn: () => void) { this.push = fn; } });
export const soundStore = make({semitones:0,reverb:0});
export const versionStore = make(null);
