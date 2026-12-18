// The further sets of the parity matrix (docs/gpui/03-parity.md, section 7) that one run of the stand
// can shoot: the window's widths and height, the accents, the dark theme's frame shades and the accent
// taken from the cover. A shot is `<surface>@<variant>`; native.toml's [[set]] tables name the same
// shots for the native build, so sweep.py compares them pair by pair.
//
//   node tools/redesign/shots.mjs --exe <3.0.5 debug build> --source <copy of the reference profile> \
//     --label matrix --out <dir> --fixed-now 1797163200000 --seed 7 --dump-layout --skip-empty \
//     --shots-file tools/gpui-parity/matrix.mjs --only <ids>
//
// The languages and the system scale need a run each (a profile with the language set, `--scale`),
// so they are not here: section 7 of the chapter says how they are shot.

/** The surfaces whose setups the sets repeat, as SHOTS in tools/redesign/shots.mjs has them. */
const BASE = {
  '12-songs': { setup: `S.go('Songs');` },
  '11-home': { setup: `S.go('Home');`, settle: 1800 },
  '35-settings-1': { setup: `S.go('Settings');`, settle: 1500 },
  '16-album': { setup: `S.go('AlbumInfo', { albumId: D.album.albumId });` }
};

/** The widths of the window and one short window (`max-height: 720px` in the view). */
export const SIZES = [
  [1279, 900],
  [1023, 900],
  [900, 900],
  [800, 900],
  [700, 900],
  [1600, 700]
];

export const ACCENTS = ['violet', 'pink', 'red', 'orange', 'green', 'teal', 'graphite'];
export const SHADES = ['charcoal', 'graphite', 'grey', 'lightGrey'];

const sized = Object.entries(BASE).flatMap(([id, base]) =>
  SIZES.map(([width, height]) => ({
    id: `${id}@${width}x${height}`,
    surface: `${id} in a window of ${width} x ${height}`,
    setup: base.setup,
    settle: base.settle,
    view: { width, height }
  }))
);

const coloured = ['12-songs', '11-home'].flatMap((id) => [
  ...ACCENTS.map((accent) => ({
    id: `${id}@${accent}`,
    surface: `${id} in ${accent}`,
    setup: `S.setPreference('accentColor', '${accent}'); await wait(300); ${BASE[id].setup}`,
    settle: BASE[id].settle
  })),
  ...SHADES.map((shade) => ({
    id: `${id}@frame-${shade}`,
    surface: `${id} with the ${shade} frame`,
    themes: ['dark'],
    setup: `S.setPreference('frameShade', '${shade}'); await wait(300); ${BASE[id].setup}`,
    settle: BASE[id].settle
  })),
  {
    id: `${id}@cover-accent`,
    surface: `${id} with the accent of the playing song's cover`,
    setup: `S.setPreference('isAccentFromCover', true); await wait(600); ${BASE[id].setup}`,
    settle: BASE[id].settle
  }
]);

export default [...sized, ...coloured];
