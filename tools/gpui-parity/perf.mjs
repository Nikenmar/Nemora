// The web build's side of perf.py: Home at rest, then the stand's song playing, each phase marked in
// the run's marks.jsonl (api.bench.mark) for perf.py to cut what it measured from outside.
//
//   node tools/redesign/shots.mjs --exe <3.0.5 build> --source <copy of the reference profile> \
//     --label perf --out <dir> --skip-empty --themes dark --shots-file tools/gpui-parity/perf.mjs
//
// perf.py runs it on the hidden desktop. The stand has muted the player before the first shot.

const mark = (name, data = 'undefined') => `api.bench.mark('${name}', Date.now(), ${data});`;

const perf = [
  {
    id: 'perf-rest',
    surface: 'perf: Home at rest',
    setup: `S.go('Home'); await wait(3000);
      ${mark('rest-start')} await wait(10000); ${mark('rest-end')}`,
    settle: 300
  },
  {
    id: 'perf-play',
    surface: 'perf: the stand song playing',
    setup: `${mark('play', '{ path: D.song.path }')}
      S.createQueue([D.song.songId], 'songs', false, undefined, true); await wait(3000);
      ${mark('play-start')} await wait(10000); ${mark('play-end')}
      S.togglePlay(false);`,
    settle: 300
  }
];

export default perf;
