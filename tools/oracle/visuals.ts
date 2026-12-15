import { calls, set } from './visuals/ipc';
import { frameAt, getTrackVisuals, setBandShift } from './visuals/trackVisuals';

async function main() {
  const results = [];
  const full = [1, 30, 12, 0, ...Array.from({length: 13 * 65 + 2}, (_, i) => i * 31 % 256)];
  const inputs = [null, [], [1,2,0,0], [2,30,3,0,9], [1,30,4,0,1], [1,0,0,0,255],
    [1,1,2,1,255,0,128,0,255,1], full, [1,255,255,0,...new Array(256).fill(165)]];
  for (const i of [0,1,2,3,4,5,6,7,0,7,8,0,1,7,3,4,5,6,8,2,7,0]) {
    const id = ['夜','Трек','', 'd','e','f','g','h:v4','long'][i];
    const bytes = inputs[i];
    set(bytes);
    const n = calls.length;
    const pending = getTrackVisuals(id);
    if (pending !== getTrackVisuals(id)) throw new Error('second request was not coalesced');
    const track = await pending;
    const frames = [];
    if (track) {
      for (const factor of [1,0.5,1.2,2,16,0,-1]) {
        setBandShift(factor);
        for (const at of [-2,0,1/30,0.98,1,12345]) {
          const frame = frameAt(track,at);
          const bits = new Uint32Array(frame.buffer);
          frames.push({ factor, at, frame: Array.from(frame,(v,i) => Number.isNaN(v) ? null : bits[i]) });
        }
      }
    }
    results.push({id, bytes, load: calls.length > n, header: track ? [track.fps,track.bands,track.frames] : null,frames});
  }
  process.stdout.write(JSON.stringify(results));
}
void main();
