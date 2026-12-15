// Stands in for the view's `i18n.ts`, set up as it sets i18next up, with two languages at once so
// that the oracle can switch between them.
import i18next from 'i18next';

import en from '../../../apps/desktop/src/renderer/src/assets/locales/en/en.json';
import ja from '../../../apps/desktop/src/renderer/src/assets/locales/ja/ja.json';
import ru from '../../../apps/desktop/src/renderer/src/assets/locales/ru/ru.json';

const i18n = i18next.createInstance();
void i18n.init({
  resources: { en: { translation: en }, ru: { translation: ru }, ja: { translation: ja } },
  lng: 'ru',
  fallbackLng: 'en',
  interpolation: { escapeValue: false },
  initAsync: false
});

export default i18n;
