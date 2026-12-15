import { Store } from '@tanstack/react-store';
import { ipc } from '@platform/ipc';
import type { Entry_Serialize, List, Mix_Serialize, Part, Reason_Serialize, SmartList_Serialize } from '@platform/ipc';
import type { TFunction } from 'i18next';
import { currentIntensity, shuffleOptions } from './smartShuffle';

/** Home's For you (PLAN/19): the smart lists and the mix of the day, from the core (types from Rust). */
export type SmartListId = List;
export type SmartReason = Reason_Serialize;
export type SmartEntry = Entry_Serialize;
export type SmartList = SmartList_Serialize;
export type MixPart = Part;
export type Mix = Mix_Serialize;

/** The local day as the core keys the mix by it. */
export const today = () => {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
};

export const mixStore = new Store<Mix | null>(null);
export const smartListsStore = new Store<SmartList[] | null>(null);

let mixRequestSeq = 0;
let appliedMixSeq = 0;
let freshMixEpoch = 0;
let lastMixKey: string | null = null;
// NATIVE: 3.0.5 kept a flag that any answer cleared, also one to a question asked before the change.
let mixChangedAt = 0;
let inFlightReadMix: { key: string; promise: Promise<Mix> } | null = null;
let inFlightFreshCount = 0;

let smartListsSeq = 0;
let appliedSmartListsSeq = 0;
let lastSmartListsKey: string | null = null;
let smartListsChangedAt = 0;
let inFlightSmartLists: { key: string; promise: Promise<SmartList[]> } | null = null;

/** Marks the cached mix/smart lists stale so the next load refreshes from the core. */
export const invalidateForYouCache = () => {
  mixChangedAt = mixRequestSeq;
  smartListsChangedAt = smartListsSeq;
  inFlightReadMix = null;
  inFlightSmartLists = null;
};

/** Test-only reset for module-level caches and stores. */
export const resetForYouStateForTest = () => {
  mixRequestSeq = 0;
  appliedMixSeq = 0;
  freshMixEpoch = 0;
  lastMixKey = null;
  mixChangedAt = 0;
  inFlightReadMix = null;
  inFlightFreshCount = 0;
  smartListsSeq = 0;
  appliedSmartListsSeq = 0;
  lastSmartListsKey = null;
  smartListsChangedAt = 0;
  inFlightSmartLists = null;
  mixStore.setState(() => null);
  smartListsStore.setState(() => null);
};

export const loadMix = async (fresh = false): Promise<Mix> => {
  const day = today();
  const options = shuffleOptions();
  const intensity = currentIntensity();
  const key = JSON.stringify({ day, options, intensity });

  if (!fresh) {
    if (appliedMixSeq > mixChangedAt && inFlightFreshCount === 0 && lastMixKey === key && mixStore.state !== null) {
      return mixStore.state;
    }
    if (inFlightFreshCount === 0 && inFlightReadMix && inFlightReadMix.key === key) {
      return inFlightReadMix.promise;
    }
    const seq = ++mixRequestSeq;
    const epoch = freshMixEpoch;
    const promise = ipc('mix_of_day', { today: day, fresh: false, options, intensity })
      .then((mix) => {
        if (epoch !== freshMixEpoch || seq < appliedMixSeq) {
          return mixStore.state ?? mix;
        }
        appliedMixSeq = seq;
        lastMixKey = key;
        const prev = mixStore.state;
        if (!prev || JSON.stringify(prev) !== JSON.stringify(mix)) {
          mixStore.setState(() => mix);
        }
        return mixStore.state ?? mix;
      })
      .finally(() => {
        if (inFlightReadMix?.promise === promise) inFlightReadMix = null;
      });
    inFlightReadMix = { key, promise };
    return promise;
  }

  // `fresh = true` never coalesces with a cached read and invalidates any older in-flight read.
  const seq = ++mixRequestSeq;
  freshMixEpoch += 1;
  inFlightFreshCount += 1;
  try {
    const mix = await ipc('mix_of_day', { today: day, fresh: true, options, intensity });
    if (seq >= appliedMixSeq) {
      appliedMixSeq = seq;
      lastMixKey = key;
      mixStore.setState(() => mix);
    }
    return mixStore.state ?? mix;
  } finally {
    inFlightFreshCount = Math.max(0, inFlightFreshCount - 1);
  }
};

export const loadSmartLists = async (): Promise<SmartList[]> => {
  const options = shuffleOptions();
  const intensity = currentIntensity();
  const key = JSON.stringify({ options, intensity });

  if (appliedSmartListsSeq > smartListsChangedAt && lastSmartListsKey === key && smartListsStore.state !== null) {
    return smartListsStore.state;
  }
  if (inFlightSmartLists && inFlightSmartLists.key === key) {
    return inFlightSmartLists.promise;
  }

  const seq = ++smartListsSeq;
  const promise = ipc('smart_lists', { options, intensity })
    .then((lists) => {
      if (seq < appliedSmartListsSeq) {
        return smartListsStore.state ?? lists;
      }
      appliedSmartListsSeq = seq;
      lastSmartListsKey = key;
      const prev = smartListsStore.state;
      if (!prev || JSON.stringify(prev) !== JSON.stringify(lists)) {
        smartListsStore.setState(() => lists);
      }
      return smartListsStore.state ?? lists;
    })
    .finally(() => {
      if (inFlightSmartLists?.promise === promise) inFlightSmartLists = null;
    });
  inFlightSmartLists = { key, promise };
  return promise;
};

/** The sentence under a song: why it is in the list or the mix. */
export const reasonText = (reason: SmartReason, t: TFunction) =>
  // The key comes from the core, so it is a string here rather than one of the typed keys.
  (t as unknown as (key: string, options: Record<string, unknown>) => string)(`forYou.reason.${reason.key}`, {
    count: reason.count ?? 0,
    total: reason.total ?? 0,
    name: reason.name ?? ''
  });

export const partText = (part: MixPart, mix: Mix | null, t: TFunction) =>
  t(`forYou.part.${part}`, { island: mix?.island ?? '' });

/** The mix card's subtitle: what is in it, in a few words. */
export const mixSummary = (mix: Mix, t: TFunction) => {
  const has = (part: MixPart) => mix.songs.some((s) => s.part === part);
  const bits = [
    has('forgotten') ? t('forYou.summary.forgotten') : '',
    has('new') ? (mix.newArtist ? t('forYou.summary.newFrom', { name: mix.newArtist }) : t('forYou.summary.new')) : '',
    has('island') && mix.island ? t('forYou.summary.island', { name: mix.island }) : ''
  ].filter(Boolean);
  return bits.length > 0 ? bits.join(', ') : t('forYou.summary.favourites');
};
