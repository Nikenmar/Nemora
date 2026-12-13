// Layout dump of the page as it is on screen, for the GPUI parity stand (docs/gpui/03-parity.md,
// section 3). Run inside the app by `tools/redesign/shots.mjs --dump-layout`, as the body of an
// async function; returns plain data that the driver writes next to the shot.
//
// Every visible element gets its place in the tree, its box in device pixels and the computed
// styles a native port has to reproduce. Every text node gets one box per line, the line boxes a
// port compares its own text against.

const DPR = window.devicePixelRatio;
const STYLES = [
  'display', 'position', 'zIndex', 'overflowX', 'overflowY', 'opacity', 'visibility',
  'color', 'backgroundColor', 'backgroundImage', 'backgroundSize', 'backgroundPosition',
  'borderTopWidth', 'borderRightWidth', 'borderBottomWidth', 'borderLeftWidth',
  'borderTopColor', 'borderRightColor', 'borderBottomColor', 'borderLeftColor', 'borderTopStyle',
  'borderTopLeftRadius', 'borderTopRightRadius', 'borderBottomRightRadius', 'borderBottomLeftRadius',
  'boxShadow', 'outlineWidth', 'outlineColor', 'outlineStyle', 'outlineOffset',
  'transform', 'transformOrigin', 'filter', 'backdropFilter', 'mixBlendMode', 'maskImage', 'clipPath',
  'fontFamily', 'fontSize', 'fontWeight', 'fontStyle', 'fontVariationSettings', 'fontFeatureSettings',
  'lineHeight', 'letterSpacing', 'textAlign', 'textTransform', 'textDecorationLine', 'textOverflow',
  'whiteSpace', 'direction', 'objectFit', 'objectPosition',
  'paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft', 'gap', 'cursor'
];
// What a style is when nothing set it: left out of the dump to keep it readable.
const DEFAULTS = {
  position: 'static', zIndex: 'auto', overflowX: 'visible', overflowY: 'visible', opacity: '1',
  visibility: 'visible', backgroundColor: 'rgba(0, 0, 0, 0)', backgroundImage: 'none',
  backgroundSize: 'auto', backgroundPosition: '0% 0%', boxShadow: 'none', outlineStyle: 'none',
  transform: 'none', transformOrigin: null, filter: 'none', backdropFilter: 'none', mixBlendMode: 'normal',
  maskImage: 'none', clipPath: 'none', fontStyle: 'normal', fontVariationSettings: 'normal',
  fontFeatureSettings: 'normal', letterSpacing: 'normal', textTransform: 'none',
  textDecorationLine: 'none', textOverflow: 'clip', objectFit: 'fill', objectPosition: '50% 50%',
  gap: 'normal', cursor: 'auto', direction: 'ltr', textAlign: 'start', whiteSpace: 'normal'
};

const box = (r) => [r.x * DPR, r.y * DPR, r.width * DPR, r.height * DPR].map((v) => Math.round(v * 100) / 100);
const visible = (r) => r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth;

function styleOf(el) {
  const cs = getComputedStyle(el);
  const out = {};
  for (const key of STYLES) {
    const value = cs[key];
    if (value === undefined || value === '' || DEFAULTS[key] === value) continue;
    if (/^border(Top|Right|Bottom|Left)(Width|Color)$/.test(key) && cs[key.replace(/(Width|Color)$/, 'Style')] === 'none') continue;
    if (key === 'borderTopStyle' && value === 'none') continue;
    if (/Radius$/.test(key) && value === '0px') continue;
    if (/^padding/.test(key) && value === '0px') continue;
    if (/^outline/.test(key) && key !== 'outlineStyle' && cs.outlineStyle === 'none') continue;
    out[key] = value;
  }
  return out;
}

function lines(textNode) {
  const range = document.createRange();
  range.selectNodeContents(textNode);
  return [...range.getClientRects()].filter(visible).map(box);
}

const elements = [];
const texts = [];
function walk(el, path) {
  const rect = el.getBoundingClientRect();
  const cs = getComputedStyle(el);
  if (cs.display === 'none') return;
  // The element's own index in `elements`, or null when it is not drawn (its text still is).
  let self = null;
  if (visible(rect) && cs.visibility !== 'hidden') {
    self = elements.length;
    const entry = { path, tag: el.tagName.toLowerCase(), box: box(rect), style: styleOf(el) };
    const parity = el.getAttribute('data-parity') ?? el.getAttribute('data-shot');
    if (parity) entry.parity = parity;
    const role = el.getAttribute('role');
    if (role) entry.role = role;
    const label = el.getAttribute('aria-label');
    if (label) entry.label = label;
    if (el instanceof HTMLImageElement) entry.image = { natural: [el.naturalWidth, el.naturalHeight], complete: el.complete };
    if (el instanceof SVGElement && el.tagName.toLowerCase() === 'svg') entry.svg = true;
    if (el instanceof HTMLCanvasElement) entry.canvas = [el.width, el.height];
    elements.push(entry);
  }
  let n = 0;
  for (const child of el.childNodes) {
    if (child.nodeType === Node.TEXT_NODE) {
      const text = child.textContent;
      if (!text.trim()) continue;
      const boxes = lines(child);
      if (boxes.length) texts.push({ parent: self, text, lines: boxes });
    } else if (child.nodeType === Node.ELEMENT_NODE) {
      walk(child, `${path}/${child.tagName.toLowerCase()}[${n++}]`);
    }
  }
}
walk(document.body, 'body');

return {
  url: location.href,
  viewport: [innerWidth, innerHeight],
  devicePixelRatio: DPR,
  theme: document.documentElement.className,
  language: document.documentElement.lang,
  elements,
  texts
};
