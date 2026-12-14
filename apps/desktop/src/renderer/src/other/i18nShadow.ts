/**
 * L8 (docs/gpui/04-logic-to-rust.md): the view's translations from the core, in shadow.
 *
 * i18next translates every string as before, and the view shows its answer. An i18next
 * post-processor sends the same call (key, language, options) to the Rust port (`nemora-i18n`,
 * command `i18n_t`), and any text that comes back different is written to the shadow log
 * (`nemora.shadow.i18n`, the last 50, and the console). Each distinct call is asked once. Nothing the
 * view shows depends on the answer.
 *
 * Calls the port does not take are not asked: a key given as a list, an option that is a function,
 * and `formatParams` other than the date formats the port knows. `<Trans>` lays its string out in
 * React; only the `t()` under it is compared here (the layout is compared by the oracle).
 */
import { ipc, type I18nArg } from '@platform/ipc';
import type { PostProcessorModule } from 'i18next';

export const SHADOW_LOG_KEY = 'nemora.shadow.i18n';
const LOG_LIMIT = 50;

const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Calls already compared, so a string drawn on every render is asked for once. */
const asked = new Set<string>();
const ASKED_LIMIT = 5000;

const firstTime = (call: string) => {
  if (asked.has(call)) return false;
  if (asked.size >= ASKED_LIMIT) asked.clear();
  asked.add(call);
  return true;
};

const log = (key: string, detail: string) => {
  try {
    const list = JSON.parse(localStorage.getItem(SHADOW_LOG_KEY) ?? '[]') as unknown[];
    localStorage.setItem(SHADOW_LOG_KEY, JSON.stringify([...list, { at: Date.now(), key, detail }].slice(-LOG_LIMIT)));
  } catch {
    /* a full or blocked storage: the console still has it */
  }
  console.warn(`[i18n shadow] ${key}: ${detail}`);
};

/** The `formatParams` date formats the port knows, by their name there. */
const DATE_FORMATS: Record<string, Intl.DateTimeFormatOptions> = {
  yearMonthDayLong: { year: 'numeric', month: 'long', day: 'numeric' },
  weekdayYearMonthDayLong: { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' }
};

const sameOptions = (a: object, b: object) => {
  const entries = Object.entries(a);
  return (
    entries.length === Object.keys(b).length &&
    entries.every(([name, value]) => (b as Record<string, unknown>)[name] === value)
  );
};

/** An option's value as the port takes it; `null` for one it does not take. */
const encode = (value: unknown): I18nArg | null => {
  if (value === undefined) return { kind: 'unset' };
  if (value === null) return { kind: 'null' };
  if (typeof value === 'string') return { kind: 'text', value };
  if (typeof value === 'number') return { kind: 'number', value };
  if (typeof value === 'boolean') return { kind: 'bool', value };
  if (value instanceof Date) {
    if (Number.isNaN(value.getTime())) return null;
    return {
      kind: 'date',
      value: [
        value.getFullYear(),
        value.getMonth() + 1,
        value.getDate(),
        value.getHours(),
        value.getMinutes(),
        value.getSeconds()
      ]
    };
  }
  if (Array.isArray(value)) return { kind: 'list', value: value.map((item) => (item == null ? '' : String(item))) };
  if (typeof value === 'object') return { kind: 'object' };
  return null;
};

type Call = { language: string; key: string; args: [string, I18nArg][]; dateFormats: [string, string][] };

/** The call as the port takes it, or `null` when it does not. */
export const portCall = (key: unknown, options: Record<string, unknown>, language: string): Call | null => {
  if (typeof key !== 'string') return null;
  const args: [string, I18nArg][] = [];
  const dateFormats: [string, string][] = [];
  for (const [name, value] of Object.entries(options)) {
    if (name === 'formatParams') {
      if (value == null) continue;
      if (typeof value !== 'object') return null;
      for (const [param, wanted] of Object.entries(value as Record<string, object | null>)) {
        const set = Object.entries(DATE_FORMATS).find(([, known]) => wanted && sameOptions(wanted, known));
        if (!set) return null;
        dateFormats.push([param, set[0]]);
      }
      continue;
    }
    const arg = encode(value);
    if (!arg) return null;
    args.push([name, arg]);
  }
  return { language, key, args, dateFormats };
};

const ask = (call: Call, shown: string) => {
  if (!firstTime(JSON.stringify(call))) return;
  ipc('i18n_t', call)
    .then((core) => {
      if (core !== shown)
        log(
          call.key,
          `${call.language} view ${JSON.stringify(shown)}, core ${JSON.stringify(core)}, options ${JSON.stringify(call.args)}`
        );
    })
    .catch((error: unknown) => console.warn(`[i18n shadow] the core did not answer ${call.key}`, error));
};

/** The post-processor that asks the port; it gives i18next's text back unchanged. */
export const i18nShadow: PostProcessorModule = {
  type: 'postProcessor',
  name: 'rustShadow',
  process(value, key, options, translator) {
    if (!isTauri || typeof value !== 'string') return value;
    try {
      const language = (options.lng as string | undefined) || (translator as { language?: string }).language;
      const call = language ? portCall(key, options as Record<string, unknown>, language) : null;
      if (call) ask(call, value);
    } catch (error) {
      console.warn('[i18n shadow] could not ask the core', error);
    }
    return value;
  }
};
