// The primitive states of the parity matrix (docs/gpui/03-parity.md, section 7): the showcase
// dialog (00-primitives) with one primitive hovered, or with the keyboard focus moved n Tabs in.
// The rest and disabled states are in 00-primitives itself. Pressed is not shot: on the web it is
// only the `active:scale-[0.97]` press, which waits for the native build's motion work.
//
//   node tools/redesign/shots.mjs --exe <3.0.5 debug build> --label states --out <dir> \
//     --fixed-now 1797163200000 --seed 7 --dump-layout --skip-empty \
//     --shots-file tools/gpui-parity/primitive-states.mjs --only <the ids below, comma-separated>
//
// Each shot writes <out>/<label>/input/<id>.<theme>.json: the hovered element's box, and the
// element that has the focus, so a focus shot says which primitive it caught.

// The tooltip a hovered or focused button raises is the shell's tooltip layer, ported with the
// shell (docs/gpui/05-ui-port.md, U2); the primitive's own state is shot without it. A constructed
// sheet, because the app's content security policy refuses a <style> element added by a script.
const SHOWCASE =
  `S.prompt('showcase');` +
  `const noTooltips = new CSSStyleSheet();` +
  `noTooltips.replaceSync('[role=tooltip] { display: none !important; }');` +
  `document.adoptedStyleSheets = [...document.adoptedStyleSheets, noTooltips];`;
const BUTTONS = 'dialog section:nth-of-type(1)';
const CONTROLS = 'dialog section:nth-of-type(2)';

/** Hovered primitives: id suffix and the element the mouse goes to. */
export const HOVERED = [
  ['button-primary', `${BUTTONS} > button:nth-of-type(1)`],
  ['button-secondary', `${BUTTONS} > button:nth-of-type(2)`],
  ['button-outline', `${BUTTONS} > button:nth-of-type(3)`],
  ['button-ghost', `${BUTTONS} > button:nth-of-type(4)`],
  ['button-danger', `${BUTTONS} > button:nth-of-type(5)`],
  ['button-icon-active', `${BUTTONS} > button:nth-of-type(7)`],
  ['button-icon', `${BUTTONS} > button:nth-of-type(8)`],
  ['segmented-option', `${CONTROLS} [role=radio]:nth-of-type(2)`],
  ['toggle', `${CONTROLS} [role=switch]`],
  ['checkbox', `${CONTROLS} .checkbox-and-labels-container`],
  ['dropdown', `${CONTROLS} .dropdown`],
  ['field', 'dialog input[placeholder="Search songs"]']
];

/** How many Tabs the focus shots go: far enough to pass every primitive in the dialog. */
export const TABS = 22;

const surfaces = [
  ...HOVERED.map(([name, selector]) => ({
    id: `00-primitives-hover-${name}`,
    surface: `Primitives showcase, ${name} hovered`,
    setup: SHOWCASE,
    input: [{ hover: selector }],
    settle: 900
  })),
  ...Array.from({ length: TABS }, (_, i) => ({
    id: `00-primitives-focus-${String(i + 1).padStart(2, '0')}`,
    surface: `Primitives showcase, focus ${i + 1} Tab${i ? 's' : ''} in`,
    setup: SHOWCASE,
    input: [{ tab: i + 1 }],
    settle: 900
  }))
];

export default surfaces;
