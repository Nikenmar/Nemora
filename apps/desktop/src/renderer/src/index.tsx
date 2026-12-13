import { Buffer } from 'buffer';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import { suppressNativeContextMenu } from './other/nativeContextMenu';

// Must happen before any dynamic import below. node-id3 and the base64 helpers
// pulled in by the tag and artwork paths are CommonJS packages that expect a
// GLOBAL Buffer to exist while their module body is evaluated - not merely an
// importable one. Electron's renderer had it; WebView2 does not, and the
// failure surfaces as "ReferenceError: Buffer is not defined" during startup,
// far from the package that actually needs it.
if (typeof (globalThis as { Buffer?: unknown }).Buffer === 'undefined') {
  (globalThis as { Buffer?: unknown }).Buffer = Buffer;
}

// Before anything renders, and outside `mount()` so a startup failure is
// covered too: WebView2 offers its own Back/Reload/Save as/Print/Inspect menu
// wherever the app does not open one, which Electron never did.
suppressNativeContextMenu();

/**
 * Taken at module scope on purpose: it is the cutoff for cleaning up temporary
 * artwork, and everything this run writes there happens after this line. Taking
 * it later would let the cleanup treat a cover this session just produced as
 * leftover from the last one.
 */
const bootedAt = new Date();

const container = document.getElementById('root') as HTMLElement;
const root = createRoot(container);

/** True inside the Tauri shell; false under Electron and in plain browsers. */
const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/**
 * The window starts hidden (`visible: false` in tauri.conf.json) and is revealed
 * once its first page is finished, so it opens on that page as it will stay:
 * no white window, no shell without its page, no list without its rows
 * (`revealWindowWithFirstContent`).
 *
 * REVEALING MUST NOT DEPEND ON STARTUP SUCCEEDING. A window that is never shown
 * is an app that did not start, with no error on screen to say so - which is
 * worse than any flash. Hence: a timer arms a safety reveal unless a marked
 * auto-launch has an explicitly mirrored hidden preference, the error path
 * always reveals, and the call is idempotent.
 */
const REVEAL_DEADLINE_MS = 4000;
const AUTO_LAUNCH_ARGUMENT = '--autostart';
const HIDDEN_STARTUP_PREFERENCE_KEY = 'nemora:openWindowAsHiddenOnSystemStart';
const AUTO_LAUNCH_REPAIR_KEY = 'nemora:autostartMarkerRegistrationVersion';
const AUTO_LAUNCH_REPAIR_VERSION = '1';
let windowRevealed = false;
let revealWindowOnSuccessfulMount = true;

const readStartupState = (key: string): string | null => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};

const writeStartupState = (key: string, value: string): void => {
  try {
    localStorage.setItem(key, value);
  } catch (error) {
    console.error('Could not persist startup state.', error);
  }
};

const startupArgsPromise: Promise<string[]> = isTauri
  ? import('@tauri-apps/api/core')
      .then(({ invoke }) => invoke<string[]>('startup_args'))
      .catch((error: unknown) => {
        console.error('Could not read the startup arguments.', error);
        return [];
      })
  : Promise.resolve([]);

/** A point in the start for the bench (`--bench`); without the flag the command does nothing. */
const benchMark = (name: string, data?: Record<string, unknown>): void => {
  if (!isTauri) return;
  void import('@platform/ipc')
    .then(({ ipc }) => ipc('bench_mark', { name, at: Date.now(), data: data ?? null }))
    .catch(() => undefined);
};

const REVEAL_MARK = 'nemora-reveal';

const nextFrame = (): Promise<void> => new Promise((resolve) => requestAnimationFrame(() => resolve()));

/**
 * Resolves once a frame drawn after this call has been presented, not merely drawn: Element
 * Timing reports the presentation time of the frame that first paints an element, so a mark
 * painted now is reported once the page as it stands now is on the window's surface. Without
 * Element Timing, three frames; without any report, `deadlineMs`.
 */
const framePresented = (deadlineMs = 250): Promise<{ via: string; ms: number }> =>
  new Promise((resolve) => {
    const started = performance.now();
    const mark = document.createElement('span');
    const observer = new PerformanceObserver((list) => {
      const entries = list.getEntries() as (PerformanceEntry & { identifier?: string })[];
      if (entries.some((entry) => entry.identifier === REVEAL_MARK)) done('element-timing');
    });
    let settled = false;
    const done = (via: string): void => {
      if (settled) return;
      settled = true;
      observer.disconnect();
      clearTimeout(deadline);
      mark.remove();
      resolve({ via, ms: Math.round(performance.now() - started) });
    };
    const deadline = setTimeout(() => done('deadline'), deadlineMs);
    if (!PerformanceObserver.supportedEntryTypes?.includes('element')) {
      void nextFrame()
        .then(nextFrame)
        .then(nextFrame)
        .then(() => done('frames'));
      return;
    }
    observer.observe({ type: 'element', buffered: false });
    // A full stop in the window's top-left corner, in the frame's own colour: it has to be painted
    // to be reported (text a pixel high never is), and is removed as soon as it is.
    mark.setAttribute('elementtiming', REVEAL_MARK);
    mark.setAttribute('aria-hidden', 'true');
    mark.textContent = '.';
    mark.style.cssText =
      'position:fixed;left:0;top:0;z-index:2147483647;font-size:12px;line-height:12px;pointer-events:none;color:rgb(var(--chrome));';
    document.body.append(mark);
  });

/**
 * Shows the window; with `whenReady`, shows it concealed and lifts that once `whenReady` resolves.
 *
 * A hidden window is not composited, so waiting while hidden cannot produce the page: the frames
 * only exist once the window is shown. Concealed (a DWM cloak, window_reveal.rs), the window is
 * shown to Windows and to WebView2, which lays out and paints into it, and to nobody on screen.
 * If concealing fails the window is shown at once, as before.
 */
const revealWindow = (whenReady?: () => Promise<void>): void => {
  if (!isTauri || windowRevealed) return;
  windowRevealed = true;
  void (async () => {
    const [{ getCurrentWindow }, { ipc, stopWatchingCalls }] = await Promise.all([
      import('@tauri-apps/api/window'),
      import('@platform/ipc')
    ]);
    const appWindow = getCurrentWindow();
    const concealed = whenReady
      ? await ipc('window_conceal', { concealed: true }).then(
          () => true,
          () => false
        )
      : false;
    try {
      await appWindow.show();
      benchMark('window-shown', { concealed });
      if (concealed && whenReady) {
        await whenReady();
        // The frame with the finished page has to reach the window before it is revealed. A frame
        // drawn on the main thread is not yet a frame presented: the covers were still being
        // rasterised, and the window showed the list's header alone for 30-80 ms.
        benchMark('frame-presented', await framePresented());
      }
    } finally {
      stopWatchingCalls();
      delete document.documentElement.dataset.unrevealed;
      // Never left concealed: a concealed window is a window nobody can see.
      if (concealed) await ipc('window_conceal', { concealed: false }).catch(() => undefined);
      benchMark('window-revealed');
    }
    // The redesign's screenshot stand runs in the background and must not take the focus.
    if (!(await ipc('bench_background').catch(() => false))) await appWindow.setFocus();
  })().catch((error: unknown) => console.error('Failed to reveal the window', error));
};

/** Reveals after the frame that actually paints, not the one that schedules it. */
const revealWindowAfterPaint = (): void => {
  requestAnimationFrame(() => requestAnimationFrame(() => revealWindow()));
};

/**
 * Reveals once the first page is finished (`./other/firstContent`): its loaders gone, the calls it
 * made answered and rendered, its covers loaded and decoded, and that frame presented. The window
 * appears with the page as it will stay, where it used to show white, then the shell, then the
 * page's header, then its rows (~400 ms of half-built frames).
 */
const revealWindowWithFirstContent = (pendingCalls: ReadonlyMap<Promise<unknown>, string>): void => {
  revealWindow(async () => {
    const { waitForFirstContent } = await import('./other/firstContent');
    const report = await waitForFirstContent(container, pendingCalls);
    benchMark('first-content', { ...report });
  });
};

if (isTauri)
  setTimeout(() => {
    void startupArgsPromise.then((startupArgs) => {
      const autoLaunched = startupArgs.includes(AUTO_LAUNCH_ARGUMENT);
      const hiddenStartupPreference = readStartupState(HIDDEN_STARTUP_PREFERENCE_KEY);

      // A marker plus an explicitly mirrored preference is the only state that
      // may suppress the safety reveal. Missing or unreadable state means this
      // was a normal launch until proven otherwise, so the user gets a window.
      if (!autoLaunched || hiddenStartupPreference !== 'true') revealWindow();
    });
  }, REVEAL_DEADLINE_MS);

/** Everything console.error saw, so the self-check can fail on silent errors. */
const capturedConsoleErrors: string[] = [];

/**
 * Startup order matters here, and every step exists because something broke
 * without it.
 *
 * Nothing that touches `window.api` may be imported STATICALLY. A static import
 * is hoisted and evaluated before any code in this module, and two renderer
 * modules use the API at their own top level: `./i18n` awaits
 * `window.api.userData.getUserData()` (i18n.ts:24), and `./App` pulls in
 * store.ts, which calls `storage.checkLocalStorage()` at module scope
 * (store.ts:9).
 *
 * Under Electron that was safe - the preload created `window.api` before the
 * bundle ran at all. Under Tauri this file installs the bridge, so an eager
 * import of either module crashed with "Cannot read properties of undefined
 * (reading 'userData')" and left the window blank.
 *
 * Hence: install the bridge, migrate legacy storage, hydrate the stores, and
 * only then let anything else load. Skipping the migration would be worse than
 * a blank window, because checkLocalStorage() "repairs" a store it considers
 * invalid by writing defaults - destroying the SongGuessr save that the
 * migration is about to import.
 */
async function mount() {
  if (isTauri) {
    // Electron created its window with webPreferences.zoomFactor 0.9
    // (src/main/main.ts:173) and Tauri has no such option, so the zoom is set
    // here. 0.95 rather than 0.9 since the redesign: its type scale is smaller
    // than the old one, and at 0.9 the whole interface read a little too small.
    const { getCurrentWebview } = await import('@tauri-apps/api/webview');
    await getCurrentWebview()
      .setZoom(0.95)
      .catch(() => undefined);

    // Renderer failures used to land only in a devtools console, which means a
    // user's bug report contains nothing. Forward them to the log file, where
    // src/main's Electron logger used to put them.
    const { error: logError } = await import('@tauri-apps/plugin-log');
    const originalConsoleError = console.error.bind(console);
    console.error = (...args: unknown[]) => {
      originalConsoleError(...args);
      capturedConsoleErrors.push(
        args.map((a) => (a instanceof Error ? `${a.name}: ${a.message}` : String(a))).join(' ')
      );
      void logError(
        args
          .map((a) =>
            a instanceof Error ? `${a.name}: ${a.message}\n${a.stack ?? ''}` : String(a)
          )
          .join(' ')
      ).catch(() => undefined);
    };
    window.addEventListener('unhandledrejection', (event) => {
      const reason = event.reason;
      const detail =
        reason instanceof Error
          ? `${reason.name}: ${reason.message}
${reason.stack ?? ''}`
          : String(reason);
      capturedConsoleErrors.push(`Unhandled rejection: ${detail}`);
      void logError(`Unhandled rejection: ${detail}`).catch(() => undefined);
    });

    // External APIs go through Rust.
    //
    // In Electron this network code ran in the MAIN process, where fetch has no
    // CORS enforcement. In a webview it is an ordinary browser request from
    // http://tauri.localhost, and Deezer and Last.fm send no
    // Access-Control-Allow-Origin - so every artist bio, lyric lookup and
    // scrobble failed with "TypeError: Failed to fetch".
    //
    // Only remote http(s) URLs are redirected; same-origin requests and the
    // nemora:// scheme keep the native fetch, which serves audio and artwork.
    const { info } = await import('@tauri-apps/plugin-log');
    const { fetch: tauriFetch } = await import('@tauri-apps/plugin-http');
    const browserFetch = globalThis.fetch.bind(globalThis);
    globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
      const isRemote = /^https?:\/\//i.test(url) && !/^https?:\/\/[^/]*\.localhost\//i.test(url);
      return isRemote ? tauriFetch(input, init) : browserFetch(input, init);
    }) as typeof globalThis.fetch;

    const { installApi } = await import('@platform/api');
    installApi();

    // NO automatic migration from Nora here. This gate was correct while the
    // Tauri build still WAS Nora and was migrating its own profile in place.
    // After the rebrand it did something else entirely: a first launch of
    // Nemora on a machine that has Nora silently adopted Nora's renderer state
    // - queue, sort orders, equalizer, duels, SongGuessr - while the library,
    // playlists and statistics stayed empty, because those live in the JSON
    // stores it does not touch. That half-imported profile is exactly the
    // mixed state docs/tauri-port/00-PLAN.md forbids, and the user never asked
    // for it. Adopting Nora's data is now one explicit action: Settings ->
    // Import from Nora, which moves the stores, the artwork and those same
    // three localStorage keys together. The decoding machinery in
    // @platform/migration is still used - by that import.
    const { hydrateRuntime } = await import('@platform/runtime');
    await hydrateRuntime();

    const startupArgs = await startupArgsPromise;
    const userData = await window.api.userData.getUserData();
    const autoLaunched = startupArgs.includes(AUTO_LAUNCH_ARGUMENT);
    const hideAutoLaunchedWindow =
      autoLaunched &&
      userData.preferences?.autoLaunchApp === true &&
      userData.preferences?.openWindowAsHiddenOnSystemStart === true;

    revealWindowOnSuccessfulMount = !hideAutoLaunchedWindow;
    writeStartupState(
      HIDDEN_STARTUP_PREFERENCE_KEY,
      String(userData.preferences?.openWindowAsHiddenOnSystemStart === true)
    );

    // Versions before the marker was added registered only the executable.
    // Re-enabling through the configured plugin overwrites that old entry with
    // `--autostart`. Persist a renderer-side migration version so a normal
    // launch repairs it once rather than rewriting the registry every time.
    if (userData.preferences?.autoLaunchApp) {
      if (autoLaunched) {
        writeStartupState(AUTO_LAUNCH_REPAIR_KEY, AUTO_LAUNCH_REPAIR_VERSION);
      } else if (readStartupState(AUTO_LAUNCH_REPAIR_KEY) !== AUTO_LAUNCH_REPAIR_VERSION) {
        try {
          await window.api.settingsHelpers.toggleAutoLaunch(true);
          writeStartupState(AUTO_LAUNCH_REPAIR_KEY, AUTO_LAUNCH_REPAIR_VERSION);
          await info('Updated the auto-launch registration with the startup marker.');
        } catch (error) {
          console.error('Could not update the auto-launch registration.', error);
        }
      }
    }

    await info(`Nemora started. navigator.onLine=${navigator.onLine}.`);
  }

  if (isTauri) {
    // The shell controllers were built but never started, so the tray icon
    // simply never existed and the taskbar buttons only appeared once playback
    // toggled - at launch, with a paused track, nothing had told Windows what
    // to draw. src/main/main.ts:252 created the tray during boot and
    // manageTaskbarPlaybackButtonControls seeded the buttons the same way.
    const { TrayController, tauriWindowPort, tauriTrayFactory, tauriExitPort } = await import(
      '@platform/shell'
    );
    const { persistSessionBeforeQuit, startQuitPersistence } = await import('@platform/api');

    // Every way out of the app has to write the session first. Our own titlebar
    // already did; the tray's Exit killed the process directly, and Alt+F4 or
    // the taskbar's Close never reached the renderer at all, so both dropped the
    // playback position and the repeat/shuffle state on the floor.
    await startQuitPersistence().catch((error: unknown) =>
      console.error('Quit persistence could not be installed', error)
    );

    const tray = new TrayController(
      tauriWindowPort,
      tauriTrayFactory,
      tauriExitPort,
      persistSessionBeforeQuit
    );
    await tray.start().catch((error: unknown) => console.error('Tray failed to start', error));

    // Seeds the thumbbar and keeps its native light/dark icons following
    // Windows. This used to be one raw invoke that computed the theme once and
    // was never repeated, so the icons only corrected themselves the next time
    // playback toggled.
    const { startTaskbarButtons, startWindowGeometry, startWindowBackgroundSync } = await import(
      '@platform/api'
    );
    startTaskbarButtons();

    // Feeds the OBS now-playing widget served on 127.0.0.1 by the shell. Doing
    // it from the bootstrap, not from a component, keeps the widget correct
    // while the player sits on a page that renders no player bar at all.
    const { startObsWidgetFeed } = await import('./other/obsWidgetFeed');
    startObsWidgetFeed();

    // Paints the window and webview layers in the user's actual theme. The
    // config already paints them dark from the first frame; this is what keeps
    // a light-theme profile from getting a dark edge while resizing.
    startWindowBackgroundSync();

    // Restores the saved window rect and installs the move/resize listeners
    // that persist it. Nothing did this before: `windowDiamensions` was never
    // written by any production path, so a resized window reopened at the
    // default size every launch.
    await startWindowGeometry().catch((error: unknown) =>
      console.error('Window geometry could not be restored', error)
    );

    // Watch the music folders for changes made outside the app, and reconcile
    // them once on the way in: the watches only see what happens while the app
    // is running, so a track dropped into a music folder with the player closed
    // was invisible until the user found the manual resync button.
    //
    // Deliberately not awaited: this is filesystem work, and nothing about
    // showing the player should wait on it. The reconciliation walks the roots
    // natively and parses only paths the catalog does not already hold.
    void import('@platform/runtime').then(({ getRuntime }) =>
      getRuntime()
        .startLibraryWatcher({ reconcile: true })
        .catch((error: unknown) => console.error('Library watcher failed to start', error))
    );

    // Covers left by songs played from outside the library in earlier runs. The
    // cutoff is the moment this run began, so a cover created by an "Open with"
    // launch that is still starting up cannot be swept away underneath it.
    void import('@platform/runtime').then(({ getRuntime }) =>
      getRuntime()
        .clearStaleTempArtwork(bootedAt)
        .catch((error: unknown) => console.error('Stale temp artwork was not cleared', error))
    );

    // The update check. The client was written with the port and then never
    // called from anywhere, so the app shipped with an updater feed, a signed
    // artifact and no code that ever asked whether an update existed.
    //
    // Deliberately NOT awaited: it reaches the network, and nothing about
    // starting the player should wait on that. It is also deferred past first
    // paint: an offer that appears while the window is still assembling reads
    // as a fault rather than an offer.
    //
    // Skipped entirely while being benchmarked. A startup measurement that
    // waits for the CPU to go quiet would otherwise be timing a request to
    // GitHub - the same build measured 3.6 s and 11.8 s on one machine purely
    // on how fast that request came back.
    const { invoke: invokeCommand } = await import('@tauri-apps/api/core');
    const benchmarking = await invokeCommand<boolean>('benchmark_mode').catch(() => false);
    if (!benchmarking) {
      void Promise.all([import('@platform/updater'), import('./other/updateOffer')]).then(async ([{ createTauriUpdater }, offer]) => {
        const { isInDevelopment } = window.api.properties;
        const updater = createTauriUpdater({
          isDevelopment: isInDevelopment,
          // The offer and the download show in Nemora's own update card (UpdateCard).
          confirm: (update) =>
            offer.askToUpdate({
              version: update.version,
              currentVersion: update.currentVersion,
              notes: update.body,
              date: update.date
            }),
          onProgress: (progress) => offer.reportProgress(progress),
          logger: {
            debug: (message, data) => console.debug(message, data),
            info: (message, data) => console.info(message, data),
            warn: (message, data) => console.warn(message, data),
            error: (message, data) => console.error(message, data)
          }
        });
        await new Promise((resolve) => setTimeout(resolve, 4000));
        const result = await updater.checkForUpdates();
        // A failed check is reported, never folded into "you are up to date":
        // someone who cannot reach the server should know that.
        if (result.status === 'failed') {
          console.error('Update check failed.', result.error);
          offer.dismissUpdate();
        }
      });
    }
  }

  await import('./i18n');
  const { default: App } = await import('./App');
  // PLAN/21 P21.4: the local state written to the core as well, and compared at each start.
  if (isTauri) {
    void import('./other/persistShadow')
      .then(({ startPersistShadow }) => startPersistShadow())
      .catch((error: unknown) => console.warn('[persist shadow] not started', error));
  }

  // The calls the first page makes are what its rows wait for; counted from here until the reveal.
  const { watchCalls, stopWatchingCalls } = await import('@platform/ipc');
  const pendingCalls = watchCalls();
  // Motion is held until the reveal (styles.css, viewTransition.ts). Not when the safety reveal
  // already showed the window, which would leave it held for the whole session.
  if (revealWindowOnSuccessfulMount && !windowRevealed) document.documentElement.dataset.unrevealed = '';
  benchMark('view-render');
  root.render(
    <StrictMode>
      <App />
    </StrictMode>
  );
  if (revealWindowOnSuccessfulMount) revealWindowWithFirstContent(pendingCalls);
  else stopWatchingCalls();
}

mount().catch((error: unknown) => {
  // Never fall through to the app with un-migrated storage: that is how someone
  // silently loses their listening history. Show the failure instead.
  const detail =
    error instanceof Error
      ? `${error.name}: ${error.message}\n${error.stack ?? ''}`
      : String(error);
  console.error('Nora failed to start', error);

  if (isTauri) {
    // A startup failure that exists only in a devtools console is a failure
    // nobody can report. The logger is itself an IPC call, so this is
    // best-effort.
    void import('@tauri-apps/plugin-log')
      .then(({ error: logError }) => logError(`Nora failed to start: ${detail}`))
      .catch(() => undefined);
  }

  root.render(
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        gap: '12px',
        justifyContent: 'center',
        alignItems: 'center',
        height: '100vh',
        padding: '32px',
        fontFamily: 'system-ui, sans-serif',
        textAlign: 'center'
      }}
    >
      <h1 style={{ fontSize: '18px', margin: 0 }}>Nemora could not start</h1>
      <p style={{ margin: 0, opacity: 0.75, maxWidth: '52ch' }}>
        Your existing data was left untouched. Restart Nemora to try again; if this keeps happening,
        report the error below.
      </p>
      <pre
        style={{
          margin: 0,
          padding: '12px',
          maxWidth: '80ch',
          overflow: 'auto',
          textAlign: 'left',
          opacity: 0.9
        }}
      >
        {detail}
      </pre>
    </div>
  );
  // The window is hidden until something asks for it, and a startup failure is
  // exactly the case where the user must see the window rather than nothing.
  revealWindowAfterPaint();
});
