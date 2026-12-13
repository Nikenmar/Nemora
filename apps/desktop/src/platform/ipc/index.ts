/**
 * PLAN/21 P21.2: the view's one way to call a Rust command, typed from Rust.
 *
 * `generated.ts` is written from the commands themselves (`src-tauri/src/ipc_types.rs`); this file
 * only gives `invoke` those types. At run time `ipc(command, args)` is `invoke(command, args)`.
 *
 * - A command Rust types: the arguments and the answer are the generated ones.
 * - A command answering any JSON (`serde_json::Value`, `JsonAnswerCommand`): its arguments are
 *   still checked, and the answer is what the caller expects (inferred from where it goes), the
 *   view's own declaration until the core types it.
 * - An argument Rust takes as any JSON (`JsonArgsCommand`) takes whatever the view sends there.
 */
import { invoke } from '@tauri-apps/api/core';

import type { IpcCommands, JsonAnswerCommand, Value } from './generated';

export type * from './generated';

export type Command = keyof IpcCommands;
export type TypedCommand = Exclude<Command, JsonAnswerCommand>;
/** The answer; a Rust `()` arrives as `null` and carries nothing, so it is `void` here. */
export type IpcAnswer<K extends Command> = [IpcCommands[K]['ret']] extends [null] ? void : IpcCommands[K]['ret'];

/** Exactly `Value` (or `Value | null`): any JSON, where the view's declared type goes as is. */
type IsJson<T> = [Value] extends [T] ? ([Exclude<T, undefined>] extends [Value] ? true : false) : false;
type IsJsonList<T> = [T] extends [Value[]] ? ([Value[]] extends [T] ? true : false) : false;
/** A map of any JSON (`HashMap<String, Value>`): an index signature, not an object of known fields. */
type IsJsonRecord<T> = string extends keyof T ? ([T] extends [{ [key in string]: Value }] ? true : false) : false;
type ViewSends<T> = IsJson<T> extends true
  ? unknown
  : IsJsonList<T> extends true
    ? unknown[]
    : IsJsonRecord<T> extends true
      ? Record<string, unknown>
      : T;

/** What the view sends: the generated arguments, with any-JSON ones open. */
export type IpcArgs<K extends Command> = { [P in keyof IpcCommands[K]['args']]: ViewSends<IpcCommands[K]['args'][P]> };
export type ArgList<K extends Command> = Record<string, never> extends IpcArgs<K> ? [args?: IpcArgs<K>] : [args: IpcArgs<K>];

/**
 * The calls in flight, kept only while the startup reveal watches (`watchCalls`): the window is
 * uncloaked once the first page's own calls have answered, not while its rows are still on the way.
 * Each call is kept with its command's name, for the bench's account of what the reveal waited on.
 */
let watched: Map<Promise<unknown>, string> | undefined;

/** Starts a fresh watch; calls made from now on are counted until `stopWatchingCalls`. */
export const watchCalls = (): ReadonlyMap<Promise<unknown>, string> => (watched = new Map());

export const stopWatchingCalls = (): void => {
  watched = undefined;
};

/** Counts a command call while a watch is on; the call itself is returned unchanged. */
export const tracked = <T>(command: string, call: Promise<T>): Promise<T> => {
  const calls = watched;
  if (calls) {
    calls.set(call, command);
    const done = (): void => void calls.delete(call);
    void call.then(done, done);
  }
  return call;
};

export function ipc<K extends TypedCommand>(command: K, ...args: ArgList<K>): Promise<IpcAnswer<K>>;
export function ipc<K extends JsonAnswerCommand, T>(command: K, ...args: ArgList<K>): Promise<T>;
export function ipc(command: Command, args?: Record<string, unknown>): Promise<unknown> {
  return tracked(command, invoke(command, args));
}
