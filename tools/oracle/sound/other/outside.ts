// Stands in for what the sound tells the rest of the view, which the oracle does not watch:
// `@platform/ipc`, `@platform/runtime/flush`, `other/trackVisuals.ts`, `other/localKeys.ts` and the
// part of `other/appReducer.tsx` the equalizer's table reads.
export const ipc = async () => undefined;
export const registerFlush = () => undefined;
export const setBandShift = () => undefined;
export const localKeyChanged = () => undefined;
const FLAT =
  'thirtyTwo sixtyFour hundredTwentyFive twoHundredFifty fiveHundred thousand twoThousand fourThousand eightThousand sixteenThousand';
export const LOCAL_STORAGE_DEFAULT_TEMPLATE = {
  equalizerPreset: Object.fromEntries(FLAT.split(' ').map((band) => [`${band}HertzFilter`, 0]))
};
