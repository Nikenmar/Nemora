// The page side of run-edge.ps1: each file an oracle makes goes into a <pre data-path>, a failure
// into <pre id="error">.
export function emit(make: () => Record<string, string>) {
  try {
    for (const [path, text] of Object.entries(make())) {
      const pre = document.createElement('pre');
      pre.dataset.path = path;
      pre.textContent = text;
      document.body.appendChild(pre);
    }
  } catch (error) {
    const pre = document.createElement('pre');
    pre.id = 'error';
    pre.textContent = String((error as Error)?.stack ?? error);
    document.body.appendChild(pre);
  }
}
