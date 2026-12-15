// The hand-off between the native build and the web view, end to end: the view picks up a core the
// native build wrote since (slices and the view's own keys, one restart), and keeps its own blob
// over a core it wrote itself. Three --bench runs of <nemora.exe> on a copy of <profile dir>'s
// database in <run dir>; the profile itself is only read.
//   node tools/refactor/handoff-probe.mjs <nemora.exe> <profile dir> <run dir>
//   With `--native <playback_tour.exe> <song id>,<song id>,...` (an example of nemora-shell) the
//   real player of the native build plays on the profile in between and writes all of it: the view
//   must then hold every slice as that player left it. 9 checks more.
// 11 checks. A build with the hand-off passes all 11; 3.0.5 passes 2 (the view has a blob, no
// restart), the 9 about the hand-off fail.
import { spawn, execFileSync } from 'node:child_process';
import { DatabaseSync, backup } from 'node:sqlite';
import { mkdirSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';

const [EXE, GOLDEN, DIR] = process.argv.slice(2);
const NATIVE = process.argv.indexOf('--native');
const PORT = 9377;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const DB = join(DIR, 'profile', 'nemora.db');

class Cdp {
  static async connect(timeoutMs = 90_000) {
    const end = Date.now() + timeoutMs;
    for (;;) {
      try {
        const targets = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
        const page = targets.find((t) => t.type === 'page' && !t.url.startsWith('devtools://'));
        if (page) {
          const cdp = new Cdp(page.webSocketDebuggerUrl);
          await cdp.open;
          return cdp;
        }
      } catch {
        /* not up yet */
      }
      if (Date.now() > end) throw new Error('no page over CDP');
      await sleep(500);
    }
  }
  constructor(url) {
    this.id = 0;
    this.pending = new Map();
    this.ws = new WebSocket(url);
    this.open = new Promise((resolve, reject) => {
      this.ws.onopen = resolve;
      this.ws.onerror = reject;
    });
    this.ws.onmessage = (m) => {
      const data = JSON.parse(m.data);
      const w = this.pending.get(data.id);
      if (!w) return;
      this.pending.delete(data.id);
      data.error ? w.reject(new Error(data.error.message)) : w.resolve(data.result);
    };
  }
  send(method, params = {}) {
    const id = ++this.id;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }
  async eval(body) {
    const r = await this.send('Runtime.evaluate', { expression: `(async () => { ${body} })()`, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  }
}

const settings = () => {
  const db = new DatabaseSync(DB, { readOnly: true });
  const rows = Object.fromEntries(db.prepare("SELECT key, value FROM settings_device WHERE key LIKE 'view.%'").all().map((r) => [r.key, JSON.parse(r.value)]));
  db.close();
  return rows;
};
const setSettings = (pairs) => {
  const db = new DatabaseSync(DB);
  const put = db.prepare('INSERT INTO settings_device (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value');
  for (const [k, v] of Object.entries(pairs)) put.run(k, JSON.stringify(v));
  db.close();
};

async function run(label, check) {
  const app = spawn(EXE, [`--bench=${DIR}`], {
    env: { ...process.env, NEMORA_SHOTS_BACKGROUND: '1', WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
    stdio: 'ignore',
    windowsHide: true
  });
  let result;
  try {
    let cdp = await Cdp.connect();
    // Wait for the view to start and the shadow to settle (a restore reloads the page once).
    await sleep(9000);
    cdp = await Cdp.connect();
    result = await cdp.eval(`return {
      blob: JSON.parse(localStorage.getItem('localStorage') ?? 'null'),
      sound: localStorage.getItem('nemora.sound'),
      reloaded: sessionStorage.getItem('nemora.persist.reloadedFromCore'),
      log: localStorage.getItem('nemora.persist.shadowLog')
    };`);
    await check(result, cdp);
    // Let pending writes go, then quit.
    await sleep(3000);
  } finally {
    execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' });
    await sleep(2500);
  }
  console.log(`[${label}] done`);
  return result;
}

const expect = (label, ok, detail) => {
  console.log(`${ok ? 'PASS' : 'FAIL'} ${label}${ok ? '' : `: ${detail}`}`);
  if (!ok) process.exitCode = 1;
};

rmSync(DIR, { recursive: true, force: true });
mkdirSync(join(DIR, 'profile'), { recursive: true });
writeFileSync(join(DIR, 'scenario.json'), JSON.stringify({ steps: [] }));
const source = new DatabaseSync(join(GOLDEN, 'nemora.db'), { readOnly: true });
await backup(source, DB);
source.close();
{
  const db = new DatabaseSync(DB);
  db.exec("DELETE FROM settings_device WHERE key LIKE 'view.%' OR key LIKE 'queue.%'; DELETE FROM queue_items;");
  db.close();
}

// 1. A first start: the view writes its state to the core, as the web.
await run('first start', async (r, cdp) => {
  expect('the view has a blob', !!r.blob, JSON.stringify(r).slice(0, 200));
  // A sound the user set, through the view's own key.
  await cdp.eval(`localStorage.setItem('nemora.sound', '{"semitones":1}'); window.dispatchEvent(new Event('nemora:local-key-changed'));`);
});
let s = settings();
expect('the core names the web as the last writer', s['view.writtenBy'] === 'web', s['view.writtenBy']);
expect('the sound reached the core', s['view.local.nemora.sound'] === '{"semitones":1}', s['view.local.nemora.sound']);
const sorting = JSON.parse(s['view.sortingStates']);

// 2. The native build writes since: another sort, another sound.
setSettings({
  'view.sortingStates': JSON.stringify({ ...sorting, songsPage: 'zToA' }),
  'view.local.nemora.sound': '{"semitones":-3}',
  'view.writtenBy': 'native'
});
await run('after the native build', async (r) => {
  expect('the core\'s sort replaced the blob\'s', r.blob?.sortingStates?.songsPage === 'zToA', r.blob?.sortingStates?.songsPage);
  expect('the core\'s sound replaced the view\'s', r.sound === '{"semitones":-3}', r.sound);
  expect('the view restarted once', r.reloaded === '1', r.reloaded);
  expect('no shadow difference logged for it', !(r.log ?? '').includes('sortingStates'), r.log);
});
s = settings();
expect('the core names the web again', s['view.writtenBy'] === 'web', s['view.writtenBy']);
expect('the core kept the native sort', JSON.parse(s['view.sortingStates']).songsPage === 'zToA', s['view.sortingStates']);

// 3. A core the web wrote itself and that differs: the blob stays (3.0.5's rule).
setSettings({ 'view.sortingStates': JSON.stringify({ ...sorting, songsPage: 'dateAddedAscending' }), 'view.writtenBy': 'web' });
await run('own core differs', async (r) => {
  expect('the blob kept its sort', r.blob?.sortingStates?.songsPage === 'zToA', r.blob?.sortingStates?.songsPage);
  expect('no restart', r.reloaded === null, r.reloaded);
});
// 4. The native build's player itself plays on the profile; the view goes on from what it left.
if (NATIVE > 0) {
  execFileSync(process.argv[NATIVE + 1], [join(DIR, 'profile'), process.argv[NATIVE + 2]], { stdio: 'ignore' });
  const left = settings();
  expect('the core names the native build', left['view.writtenBy'] === 'native', left['view.writtenBy']);
  const slices = ['preferences', 'playback', 'queue', 'sortingStates', 'equalizerPreset', 'duels'];
  // Keys in order of name: the order inside an object says nothing.
  const plain = (value) =>
    JSON.stringify(value, (_, v) => (v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : 1))) : v));
  const native = JSON.parse(left['view.playback']);
  const stopped = JSON.parse(left['view.local.nemora.resumePosition']).position;
  await run('after the native player', async (r, cdp) => {
    for (const slice of slices) {
      const [wanted, got] = [plain(JSON.parse(left[`view.${slice}`])), plain(r.blob?.[slice])];
      // The place in the queue is kept beside it (`queueCheckpoint`) and put in as the view starts.
      if (slice === 'playback') {
        // Bringing the song back puts 0 here until the next pause (`appReducer.tsx`); where the
        // player stands is checked below.
        const { currentSong, ...rest } = r.blob?.playback ?? {};
        const { currentSong: song, ...wantedRest } = native;
        expect('the view holds the native playback', currentSong?.songId === song.songId && plain(rest) === plain(wantedRest), `${got} instead of ${wanted}`);
        continue;
      }
      const same = slice === 'queue' ? plain(r.blob?.queue?.queue) === plain(JSON.parse(left['view.queue']).queue) : wanted === got;
      expect(`the view holds the native ${slice}`, same, `${got?.slice(0, 300)} instead of ${wanted.slice(0, 300)}`);
    }
    const shown = await cdp.eval(`return document.querySelector('.current-song-duration')?.textContent`);
    const seconds = String(Math.floor(stopped)).padStart(2, '0');
    expect('the song stands where the native player left it', shown?.trim() === `00:${seconds}`, `${shown} instead of 00:${seconds}`);
    const at = JSON.stringify(r.blob?.queue?.currentSongIndex);
    expect('the view is at the same place of the queue', at === JSON.stringify(left['view.queueCheckpoint'].currentSongIndex), `${at} instead of ${JSON.stringify(left['view.queueCheckpoint'])}`);
  });
}
console.log(existsSync(DB) ? `profile: ${DB}` : '');
