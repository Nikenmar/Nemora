/*
 * Oracle: the versions in a song's context menu, `other/versionMenu.tsx` (3.0.5, copied unchanged),
 * for the Rust port (crates/nemora-app/tests/version_menu_oracle.rs): the items in three languages
 * and what each does when it is pressed. Regenerate with
 * `tools/oracle/run.ps1 -Name version-menu -Old E:\NemoraReborn\apps\desktop`.
 */
import i18next, { type TFunction } from 'i18next';

import en from '../../apps/desktop/src/renderer/src/assets/locales/en/en.json';
import ja from '../../apps/desktop/src/renderer/src/assets/locales/ja/ja.json';
import ru from '../../apps/desktop/src/renderer/src/assets/locales/ru/ru.json';
import { store } from './sound/store';
import { saved } from './sound/other/saveSoundFile';
import { songSoundStore } from './sound/other/songSound';
import { soundPanelStore, soundStore, versionStore } from './sound/other/soundEffects';
import { soundTag } from './sound/other/soundTag';
import { versionMenuItems } from './sound/other/versionMenu';

// mulberry32: only generates the inputs.
let seed = 20261218;
const prng = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = <T>(list: readonly T[]): T => list[Math.floor(prng() * list.length)];
const chance = (p: number) => prng() < p;
const aSound = () => ({
  semitones: pick([-6, -4, -2, 0, 0, 2, 3.5, 4]),
  keepPitch: chance(0.3),
  reverb: pick([0, 0, 0.35, 1]),
  size: pick(['room', 'hall', 'vast'] as const)
});

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Any = any;
const cases: unknown[] = [];
for (const [language, strings] of Object.entries({ en, ru, ja })) {
  const i18n = i18next.createInstance();
  i18n.init({
    resources: { en: { translation: en }, [language]: { translation: strings } },
    lng: language,
    fallbackLng: 'en',
    interpolation: { escapeValue: false },
    initAsync: false
  });
  for (let i = 0; i < 60; i += 1) {
    const row = pick(['s1', 's1:2', 's1:v12', 's1:v7', 's2']);
    const playing = pick([row, 's1', 's3', '']);
    const panel = aSound();
    const own = chance(0.5) ? aSound() : null;
    const version = row.includes(':v') && chance(0.9) ? { id: 12, songId: 's1', name: pick(['Slowed', 'My mix', 'Original', 'Reverb']), ...aSound() } : null;
    let act: unknown[] = [];
    Object.assign(globalThis, {
      window: {
        api: {
          tierlistsData: {
            versionCreate: async (song: string, made: object) => (act = ['make', song, made]),
            versionRemove: async (id: number) => (act = ['remove', id])
          }
        }
      }
    });
    const reset = () => {
      act = [];
      saved.length = 0;
      store.state.currentSongData = { songId: playing };
      soundStore.setState((state) => ({ ...state, ...panel }));
      versionStore.setState(() => null);
      songSoundStore.setState(() => (own ? { s1: { ...own, name: soundTag(own) ?? 'Original' } } : {}) as never);
      soundPanelStore.setState(() => false);
    };
    reset();
    const prompt = (_isVisible: boolean, content?: unknown) => (act = ['rename', (content as Any).props.versionId]);
    const items = versionMenuItems(row, 'Title', i18n.t as TFunction, prompt as never, () => undefined, version as never);
    const read = (item: Any): unknown => {
      if (item.isContextMenuItemSeperator) return 'line';
      const { label, iconName = null, isDisabled = false, innerContextMenus } = item;
      if (innerContextMenus) return { label, icon: iconName, items: innerContextMenus.map(read) };
      reset();
      const before = songSoundStore.state;
      item.handlerFunction();
      if (saved.length > 0) act = ['save', saved[0][2], saved[0][3]];
      if (soundPanelStore.state) act = ['change sound'];
      if (songSoundStore.state !== before) {
        const sound = (songSoundStore.state as Any)[row.split(':')[0]];
        if (sound) delete sound.name;
        act = ['switch', sound ?? null];
      }
      return { label, icon: iconName, disabled: isDisabled, act };
    };
    cases.push(structuredClone({ language, row, playing, panel, own, version, items: items.map(read) }));
  }
}
process.stdout.write(JSON.stringify(cases));
