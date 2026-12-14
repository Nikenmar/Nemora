// L8 (docs/gpui/04-logic-to-rust.md): the view's Intl calls as WebView2 answers them, run in headless
// Edge by run-edge.ps1. Makes two files:
//   crates/nemora-i18n/data/intl.json: what nemora_i18n::intl formats from, read off Intl itself: per
//     language and per option set the view uses, the order of a date's fields with the text between
//     them, the names of months, weekdays and day periods, and the digits; the number grouping; the
//     list patterns.
//   fixtures/synthetic/oracle/intl-expected.json: Intl's own answers on many more dates, numbers and
//     lists than the table was read from, for crates/nemora-i18n/tests/intl_oracle.rs.
// Dates are formatted in UTC from their civil fields: the view formats in local time, the port takes
// local civil fields.
import { emit } from './edgePage';

export const LANGUAGES = ['en', 'ru', 'uk', 'de', 'es', 'pt', 'it', 'fr', 'ja', 'zh-CN', 'ko', 'ar', 'hi'];

/** Every Intl.DateTimeFormat option set the view uses, by the name the port knows it by. */
export const DATE_SETS: Record<string, Intl.DateTimeFormatOptions> = {
  date: {},
  dateTime: { year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric' },
  yearMonthDayLong: { year: 'numeric', month: 'long', day: 'numeric' },
  weekdayYearMonthDayLong: { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' },
  dateMedium: { dateStyle: 'medium' },
  dateLong: { dateStyle: 'long' },
  dateMediumTimeShort: { dateStyle: 'medium', timeStyle: 'short' },
  monthShort: { month: 'short' },
  monthLong: { month: 'long' },
  weekdayShort: { weekday: 'short' },
  hour: { hour: 'numeric' },
  dayMonthLong: { day: 'numeric', month: 'long' },
  monthYearLong: { month: 'long', year: 'numeric' }
};

type Civil = [number, number, number, number, number, number];
const utc = ([y, mo, d, h, mi, s]: Civil) => {
  const date = new Date(Date.UTC(2000, mo - 1, d, h, mi, s));
  date.setUTCFullYear(y);
  return date;
};

const REFERENCE: Civil = [2026, 12, 14, 15, 4, 5];
const SINGLE_DIGITS: Civil = [2025, 1, 3, 9, 5, 7];

type Part = { lit: string } | { field: string; width?: number; names?: string[] };

function digitsOf(locale: string, numberingSystem: string) {
  const format = new Intl.NumberFormat(locale, { numberingSystem, useGrouping: false });
  return Array.from({ length: 10 }, (_, i) => format.format(i)).join('');
}

function dateTable(locale: string, options: Intl.DateTimeFormatOptions) {
  const format = new Intl.DateTimeFormat(locale, { ...options, timeZone: 'UTC' });
  const resolved = format.resolvedOptions();
  const digits = digitsOf(locale, resolved.numberingSystem);
  const parts = format.formatToParts(utc(REFERENCE));
  const alternative = format.formatToParts(utc(SINGLE_DIGITS));
  const shape = (p: Intl.DateTimeFormatPart[]) => p.map((x) => (x.type === 'literal' ? `'${x.value}'` : x.type)).join(' ');
  if (shape(parts) !== shape(alternative)) throw new Error(`${locale} ${JSON.stringify(options)}: the pattern moves with the date`);
  const isDigits = (text: string) => [...text].every((c) => digits.includes(c));
  const fieldOf = (type: string): Part => {
    const single = alternative.find((p) => p.type === type)!.value;
    switch (type) {
      case 'year':
        return { field: 'year' };
      case 'month':
        if (isDigits(single)) return { field: 'month', width: single.length };
        return {
          field: 'month',
          names: Array.from({ length: 12 }, (_, m) => format.formatToParts(utc([2026, m + 1, 14, 15, 4, 5])).find((p) => p.type === 'month')!.value)
        };
      case 'day':
      case 'hour':
      case 'minute':
      case 'second':
        if (!isDigits(single)) throw new Error(`${locale} ${type} is not digits: ${single}`);
        return { field: type, width: single.length };
      case 'weekday':
        // 2026-12-13 is a Sunday: names[0] is Sunday, as Date.getDay counts.
        return {
          field: 'weekday',
          names: Array.from({ length: 7 }, (_, d) => format.formatToParts(utc([2026, 12, 13 + d, 15, 4, 5])).find((p) => p.type === 'weekday')!.value)
        };
      case 'dayPeriod':
        return {
          field: 'dayPeriod',
          names: Array.from({ length: 24 }, (_, h) => format.formatToParts(utc([2026, 12, 14, h, 4, 5])).find((p) => p.type === 'dayPeriod')!.value)
        };
      default:
        throw new Error(`${locale} ${JSON.stringify(options)}: unexpected field ${type}`);
    }
  };
  return {
    digits,
    hourCycle: resolved.hourCycle ?? null,
    parts: parts.map((p): Part => (p.type === 'literal' ? { lit: p.value } : fieldOf(p.type)))
  };
}

function numberTable(locale: string) {
  const format = new Intl.NumberFormat(locale);
  const resolved = format.resolvedOptions();
  const part = (n: number, type: string) => format.formatToParts(n).find((p) => p.type === type)?.value ?? null;
  const integers = format.formatToParts(123456789).filter((p) => p.type === 'integer').map((p) => p.value.length);
  return {
    digits: digitsOf(locale, resolved.numberingSystem),
    group: part(123456789, 'group'),
    decimal: part(1.5, 'decimal'),
    primary: integers[integers.length - 1],
    secondary: integers.length > 2 ? integers[integers.length - 2] : integers[integers.length - 1],
    // The fewest digits a number needs before it is grouped: 4 groups 1234, 5 leaves it alone.
    minimumGroupingDigits: format.format(1234) === format.format(1234).replace(part(123456789, 'group') ?? '', '') ? 5 : 4,
    maximumFractionDigits: resolved.maximumFractionDigits
  };
}

function listTable(locale: string) {
  const format = new Intl.ListFormat(locale);
  const literals = (n: number) => {
    const items = Array.from({ length: n }, (_, i) => `\u0001${i}`);
    const parts = format.formatToParts(items);
    const between: string[] = [];
    let expect = 0;
    let text = '';
    for (const p of parts) {
      if (p.type === 'element') {
        if (p.value !== items[expect]) throw new Error(`${locale}: list elements out of order`);
        between.push(text);
        text = '';
        expect++;
      } else text += p.value;
    }
    between.push(text);
    if (between[0] !== '' || between[between.length - 1] !== '') throw new Error(`${locale}: list text outside the items`);
    return between.slice(1, -1);
  };
  const [pair] = literals(2);
  const [start, end] = literals(3);
  const four = literals(4);
  return { pair, start, middle: four[1], end };
}

const DATES: Civil[] = [
  REFERENCE,
  SINGLE_DIGITS,
  ...Array.from({ length: 12 }, (_, m): Civil => [2024, m + 1, ((m * 5) % 28) + 1, (m * 7) % 24, (m * 13) % 60, (m * 29) % 60]),
  ...Array.from({ length: 24 }, (_, h): Civil => [2026, 6, 10, h, h === 0 ? 0 : 30, 0]),
  ...Array.from({ length: 7 }, (_, d): Civil => [2027, 3, 7 + d, 12, 0, 0]),
  [1999, 12, 31, 23, 59, 59],
  [2000, 1, 1, 0, 0, 0],
  [2009, 9, 9, 9, 9, 9],
  [2031, 10, 31, 11, 11, 11],
  [1987, 2, 28, 12, 0, 0]
];
const NUMBERS = [0, 1, 2, 7, 12, 123, 999, 1000, 1234, 9999, 10000, 12345, 99999, 100000, 123456, 1234567, 12345678, 123456789, 1234567890, 0.5, 1.25, 3.14159, 1234.5678, 1.0005, 2.0625, 99.9999, 10.1];
const LISTS = [
  [],
  ['Ann'],
  ['Ann', 'Bo'],
  ['Ann', 'Bo', 'Cy'],
  ['Ann', 'Bo', 'Cy', 'Di'],
  ['Ann', 'Bo', 'Cy', 'Di', 'Ed'],
  ['Ann', 'Inés'],
  ['Ann', 'Bo', 'Ignacio'],
  ['Ann', 'hielo'],
  ['Ann', 'Hiato'],
  ['Ann', 'Hilda'],
  ['Ann', 'hi'],
  ['Ann', 'Ícaro'],
  ['Ann', 'Yolanda'],
  ['Ann', 'Oscar'],
  ['Ann', '1 inch']
];

emit(() => {
  const table = {
    engine: navigator.userAgent,
    languages: Object.fromEntries(
      LANGUAGES.map((locale) => [
        locale,
        {
          dates: Object.fromEntries(Object.entries(DATE_SETS).map(([name, options]) => [name, dateTable(locale, options)])),
          numbers: numberTable(locale),
          list: listTable(locale)
        }
      ])
    )
  };
  const expected = {
    engine: navigator.userAgent,
    dates: LANGUAGES.flatMap((locale) =>
      Object.entries(DATE_SETS).flatMap(([set, options]) => {
        const format = new Intl.DateTimeFormat(locale, { ...options, timeZone: 'UTC' });
        return DATES.map((civil) => ({ locale, set, civil, text: format.format(utc(civil)) }));
      })
    ),
    numbers: LANGUAGES.flatMap((locale) => NUMBERS.map((n) => ({ locale, n, text: n.toLocaleString(locale) }))),
    lists: LANGUAGES.flatMap((locale) => LISTS.map((items) => ({ locale, items, text: new Intl.ListFormat(locale).format(items) }))),
    plurals: LANGUAGES.flatMap((locale) => {
      const rules = new Intl.PluralRules(locale);
      return [0, 1, 2, 3, 4, 5, 6, 10, 11, 12, 14, 19, 20, 21, 22, 25, 100, 101, 102, 111, 1000, 1001, 0.5, 1.5, 2.5, 1.0005].map((n) => ({
        locale,
        n,
        category: rules.select(n)
      }));
    })
  };
  return {
    'crates/nemora-i18n/data/intl.json': JSON.stringify(table, null, 1) + '\n',
    'fixtures/synthetic/oracle/intl-expected.json': JSON.stringify(expected) + '\n'
  };
});
