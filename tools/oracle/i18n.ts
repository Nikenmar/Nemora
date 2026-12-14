// L8 (docs/gpui/04-logic-to-rust.md): the view's translations as i18next and react-i18next answer
// them in WebView2, run in headless Edge by run-edge.ps1, for crates/nemora-i18n/tests/i18n_oracle.rs.
//
// i18next is set up as the view's i18n.ts sets it up. Every key of every language is asked for: once
// without options, and with values for the placeholders its strings have in any language (and the
// strings they nest): plain ones, ones with `$` patterns, a placeholder's own text and a `$t(` in
// them, one set to undefined; plural keys with 10 counts; dates with the formatParams of the view's
// calls; lists of 1-3 names. Every <Trans> call of the view is rendered to markup with stand-in
// components, which carry text or elements of their own where the real ones do.
import i18next from 'i18next';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { Trans } from 'react-i18next';

import ar from '../../apps/desktop/src/renderer/src/assets/locales/ar/ar.json';
import de from '../../apps/desktop/src/renderer/src/assets/locales/de/de.json';
import en from '../../apps/desktop/src/renderer/src/assets/locales/en/en.json';
import es from '../../apps/desktop/src/renderer/src/assets/locales/es/es.json';
import fr from '../../apps/desktop/src/renderer/src/assets/locales/fr/fr.json';
import hi from '../../apps/desktop/src/renderer/src/assets/locales/hi/hi.json';
import it from '../../apps/desktop/src/renderer/src/assets/locales/it/it.json';
import ja from '../../apps/desktop/src/renderer/src/assets/locales/ja/ja.json';
import ko from '../../apps/desktop/src/renderer/src/assets/locales/ko/ko.json';
import pt from '../../apps/desktop/src/renderer/src/assets/locales/pt/pt.json';
import ru from '../../apps/desktop/src/renderer/src/assets/locales/ru/ru.json';
import uk from '../../apps/desktop/src/renderer/src/assets/locales/uk/uk.json';
import zhCN from '../../apps/desktop/src/renderer/src/assets/locales/zh-CN/zh-CN.json';
import { emit } from './edgePage';

type Tree = { [key: string]: string | Tree };
const BUNDLES: Record<string, Tree> = { en, ru, uk, de, es, pt, it, fr, ja, 'zh-CN': zhCN, ko, ar, hi };
const LANGUAGES = Object.keys(BUNDLES);

function instance(language: string) {
  const i18n = i18next.createInstance();
  i18n.init({
    resources: { en: { translation: en }, [language]: { translation: BUNDLES[language] } },
    lng: language,
    fallbackLng: 'en',
    interpolation: { escapeValue: false },
    initAsync: false
  });
  return i18n;
}

function flatten(tree: Tree, prefix = '', out = new Map<string, string>()) {
  for (const [key, value] of Object.entries(tree)) {
    if (typeof value === 'string') out.set(prefix + key, value);
    else flatten(value, `${prefix}${key}.`, out);
  }
  return out;
}

const PLURAL = /_(zero|one|two|few|many|other)$/;
const flat = Object.fromEntries(LANGUAGES.map((l) => [l, flatten(BUNDLES[l])]));
const allKeys = [...new Set(LANGUAGES.flatMap((l) => [...flat[l].keys()]))].sort();
const pluralBases = new Set(allKeys.filter((k) => PLURAL.test(k)).map((k) => k.replace(PLURAL, '')));
const caseKeys = [...new Set([...allKeys.map((k) => k.replace(PLURAL, '')), ...allKeys.filter((k) => PLURAL.test(k))])].sort();

const byBase = new Map<string, string[]>();
for (const l of LANGUAGES) {
  for (const [k, v] of flat[l]) {
    for (const base of new Set([k, k.replace(PLURAL, '')])) byBase.set(base, [...(byBase.get(base) ?? []), v]);
  }
}
/** The strings of a key in every language, its plural forms included. */
const stringsOf = (key: string) => byBase.get(key) ?? [];

/** A key's placeholders, with their format, from its strings and the strings they nest. */
function placeholders(key: string, seen = new Set<string>()): Map<string, string> {
  const out = new Map<string, string>();
  if (seen.has(key)) return out;
  seen.add(key);
  for (const text of stringsOf(key)) {
    for (const m of text.matchAll(/\{\{(.+?)\}\}/g)) {
      const inner = m[1].trim().replace(/^-/, '');
      const [name, ...format] = inner.split(',');
      const f = format.join(',').trim().toLowerCase();
      if (!out.has(name.trim()) || f) out.set(name.trim(), f);
    }
    for (const m of text.matchAll(/\$t\((.+?)\)/g)) {
      for (const [name, f] of placeholders(m[1].split(',')[0].trim(), seen)) if (!out.has(name) || f) out.set(name, f);
    }
  }
  return out;
}

/**
 * Placeholders inside the JSON options of a `$t(key, {…})`: the view passes numbers there. A text
 * does not parse as JSON, and one with `$&` makes i18next loop forever (the failed key comes back
 * through `str.replace`, `$&` puts the `$t(` back, and the search starts over).
 */
const IN_NESTED_OPTIONS = new Set(
  [...byBase.values()]
    .flat()
    .flatMap((text) => [...text.matchAll(/\$t\([^)]*?,\s*\{[^)]*\)/g)])
    .flatMap((m) => [...m[0].matchAll(/\{\{-?(.+?)\}\}/g)].map((n) => n[1].split(',')[0].trim()))
);

type Civil = [number, number, number, number, number, number];
type Encoded = { text: string } | { number: number } | { date: Civil } | { list: string[] } | { unset: true };
type Case = { key: string; values: [string, Encoded][]; formatParams?: Record<string, string> };

const COUNTS = [0, 1, 2, 3, 5, 11, 21, 22, 101, 1.5];
const DATES: Civil[] = [
  [2026, 12, 14, 15, 4, 5],
  [2024, 2, 29, 9, 0, 0]
];
const LISTS = [['Ann'], ['Ann', 'Bo'], ['Ann', 'Bo', 'Ignacio']];
/** The formatParams the view's calls pass, by key. */
const CALL_FORMATS: Record<string, string> = {
  'playlistsPage.createdOn': 'yearMonthDayLong',
  'settingsPage.releasedOn': 'weekdayYearMonthDayLong'
};
const FORMAT_OPTIONS: Record<string, Intl.DateTimeFormatOptions> = {
  yearMonthDayLong: { year: 'numeric', month: 'long', day: 'numeric' },
  weekdayYearMonthDayLong: { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' }
};

function cases(): Case[] {
  const out: Case[] = [];
  for (const key of caseKeys) {
    const names = placeholders(key);
    const hasDate = [...names.values()].includes('datetime');
    if (!hasDate) out.push({ key, values: [] });
    if (names.size === 0 && !pluralBases.has(key)) continue;
    const texts = [...names].filter(([n, f]) => !f && n !== 'count' && !IN_NESTED_OPTIONS.has(n)).map(([n]) => n);
    const base = (count: number, dateIndex = 0, listIndex = 1, text = (n: string) => `‹${n}›`): [string, Encoded][] =>
      [...names].map(([name, format]): [string, Encoded] => {
        if (format === 'datetime') return [name, { date: DATES[dateIndex] }];
        if (format === 'list') return [name, { list: LISTS[listIndex] }];
        if (name === 'count') return [name, { number: count }];
        if (IN_NESTED_OPTIONS.has(name)) return [name, { number: 3 }];
        return [name, { text: text(name) }];
      });
    const counts = pluralBases.has(key) ? COUNTS : [7];
    for (const count of counts) {
      const values = base(count);
      if (pluralBases.has(key) && !names.has('count')) values.push(['count', { number: count }]);
      out.push({ key, values });
    }
    if (hasDate) {
      for (const [d] of DATES.entries()) {
        out.push({ key, values: base(7, d) });
        if (CALL_FORMATS[key]) {
          const params = Object.fromEntries([...names].filter(([, f]) => f === 'datetime').map(([n]) => [n, CALL_FORMATS[key]]));
          out.push({ key, values: base(7, d), formatParams: params });
        }
      }
    }
    if ([...names.values()].includes('list')) for (const l of LISTS.keys()) out.push({ key, values: base(7, 0, l) });
    if (texts.length) {
      out.push({ key, values: base(2, 0, 1, () => 'a$&b$$c$`d') });
      // The first value holds another placeholder's text and a `$t(`. Not its own text: i18next would
      // replace it again and again up to maxReplaces, the string growing each time.
      const other = texts.length > 1 ? texts[texts.length - 1] : 'nope';
      out.push({ key, values: base(2, 0, 1, (n) => (n === texts[0] ? `{{${other}}}·$t(common.cancel)` : `‹${n}›`)) });
      out.push({ key, values: [[texts[0], { unset: true }]] });
    }
  }
  return out;
}

const decode = (values: [string, Encoded][], formatParams?: Record<string, string>) => {
  const options: Record<string, unknown> = {};
  for (const [name, v] of values) {
    if ('text' in v) options[name] = v.text;
    else if ('number' in v) options[name] = v.number;
    else if ('date' in v) options[name] = new Date(v.date[0], v.date[1] - 1, v.date[2], v.date[3], v.date[4], v.date[5]);
    else if ('list' in v) options[name] = v.list;
    else options[name] = undefined;
  }
  if (formatParams) options.formatParams = Object.fromEntries(Object.entries(formatParams).map(([n, set]) => [n, FORMAT_OPTIONS[set]]));
  return options;
};

type Own = 'nothing' | 'text' | 'elements';
type TransCall = { key: string; components?: Record<string, Own>; values?: [string, Encoded][][] };
const counts = (n: number[]) => n.map((c): [string, Encoded][] => [['count', { number: c }]]);
/** Every <Trans> call of the view: its key, its components and what they carry, its values. */
const TRANS: TransCall[] = [
  { key: 'errorPrompt.sendErrorInfo', components: { Hyperlink1: 'nothing', Hyperlink2: 'nothing' } },
  { key: 'openLinkConfirmPrompt.description', components: { span: 'text', br: 'nothing' } },
  { key: 'unsupportedFileMessagePrompt.description', components: { span: 'text', div: 'elements', br: 'nothing' } },
  { key: 'duplicateArtistsSuggestion.message', components: { div: 'nothing', span: 'elements', p: 'nothing' } },
  { key: 'separateArtistsSuggestion.message', components: { div: 'nothing', span: 'elements', p: 'nothing' }, values: counts([1, 2, 5, 21]) },
  { key: 'biography.aboutName', components: { span: 'text' } },
  { key: 'lyricsEditingPage.resetLyricsConfirmMessage', components: { br: 'nothing', p: 'nothing', span: 'nothing' } },
  { key: 'lyricsEditorHelpPrompt.subTitle1Message', components: { ol: 'nothing', li: 'nothing', ShortcutButton: 'nothing' } },
  { key: 'lyricsEditorHelpPrompt.subTitle2Message', components: { Button: 'nothing' } },
  { key: 'lyricsEditorHelpPrompt.subTitle3Message', components: { ol: 'nothing', li: 'nothing', ShortcutButton: 'nothing' } },
  { key: 'lyricsEditorSavePrompt.saveLyricsFormatInfo', components: { Hyperlink: 'nothing' } },
  { key: 'lyricsPage.lyricsProvidedBy', components: { Hyperlink: 'nothing' } },
  { key: 'lyricsPage.lyricsTranslatedBy' },
  { key: 'blacklistFolderConfirmPrompt.effect1', components: { span: 'nothing' } },
  { key: 'blacklistSongConfirmPrompt.effect1', components: { span: 'text' } },
  { key: 'blacklistSongConfirmPrompt.effect2', components: { span: 'nothing' } },
  { key: 'blacklistSongConfirmPrompt.effect3', components: { span: 'nothing' } },
  {
    key: 'searchPage.showingResultsFor',
    components: { span: 'nothing' },
    values: [[['query', { text: 'Ann & <b>"x"\'' }], ['filter', { text: 'Songs' }]]]
  },
  {
    key: 'searchPage.showingResultsForWithFilter',
    components: { span: 'nothing' },
    values: [[['query', { text: 'Ann & <b>"x"\'' }], ['filter', { text: 'Songs' }]]]
  },
  { key: 'clearLocalStoragePrompt.effect', components: { p: 'nothing', ul: 'nothing', li: 'nothing' } },
  { key: 'resetAppConfirmationPrompt.message', components: { span: 'nothing' } },
  { key: 'settingsPage.basedOnNora', components: { NoraLink: 'nothing', SandakanLink: 'nothing', ForkLink: 'nothing' } },
  { key: 'settingsPage.appLicenseNotice', components: { Button: 'nothing' } },
  { key: 'settingsPage.contact', components: { Hyperlink: 'nothing' } },
  { key: 'settingsPage.loveNora', components: { span: 'nothing', Hyperlink: 'nothing' } },
  { key: 'featArtistsSuggestion.message', components: { p: 'nothing', span: 'elements' }, values: counts([1, 2, 5, 21]) },
  { key: 'songInfoPage.byArtists', components: { By: 'nothing', span: 'nothing' }, values: LISTS.map((l): [string, Encoded][] => [['val', { list: l }]]) },
  { key: 'songMetadataResultSelectPrompt.title', components: { span: 'text' } },
  {
    key: 'songTagsEditingPage.saveTagsNotSupportedDescription',
    components: { P1: 'nothing', P2: 'nothing', Format: 'text', SupportedFormat: 'text' }
  }
];

const standIn = (name: string, own: Own) =>
  createElement(`x-${name.toLowerCase()}`, null, own === 'text' ? 'OWN' : own === 'elements' ? [createElement('x-own', { key: 'o' })] : undefined);

emit(() => {
  const instances = LANGUAGES.map(instance);
  const all = cases();
  const translated = all.map((c) => ({ ...c, texts: instances.map((i18n) => i18n.t(c.key, decode(c.values, c.formatParams)) as string) }));
  const missing = ['nope', 'common.nope', 'backend.notACode', 'a:b', 'common'];
  const exists = [...caseKeys, ...missing].map((key) => ({ key, in: instances.map((i18n) => (i18n.exists(key) ? '1' : '0')).join('') }));
  const trans = TRANS.flatMap((call) =>
    (call.values ?? [[]]).map((values) => {
      const components = call.components && Object.fromEntries(Object.entries(call.components).map(([n, own]) => [n, standIn(n, own)]));
      return {
        ...call,
        values,
        markups: instances.map((i18n) =>
          renderToStaticMarkup(createElement(Trans, { i18n, i18nKey: call.key, components, values: values.length ? decode(values) : undefined }))
        )
      };
    })
  );
  return {
    'fixtures/synthetic/oracle/i18n-expected.json':
      JSON.stringify({ engine: navigator.userAgent, languages: LANGUAGES, cases: translated, exists, trans }) + '\n'
  };
});
