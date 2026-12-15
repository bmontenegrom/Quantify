import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const css = readFileSync(new URL("../static/app.css", import.meta.url), "utf8");

const LIGHT_SELECTOR = ":root {";
const DARK_SELECTOR = ':root[data-theme="dark"] {';
const LAYOUT_PROPERTIES = new Set(["--replicas"]);
const SHARED_TOKENS = new Set(["--primary", "--radius", "--radius-sm"]);

function block(selector) {
  const start = css.indexOf(selector);
  assert.ok(start >= 0, `falta ${selector}`);
  const end = css.indexOf("}", start);
  return { start, end: end + 1, body: css.slice(start + selector.length, end) };
}

function tokens(body) {
  const out = {};
  for (const [, name, value] of body.matchAll(/(--[a-z0-9-]+)\s*:\s*([^;]+);/g)) out[name] = value.trim();
  return out;
}

const lightBlock = block(LIGHT_SELECTOR);
const darkBlock = block(DARK_SELECTOR);
const light = tokens(lightBlock.body);
const themes = { claro: light, oscuro: { ...light, ...tokens(darkBlock.body) } };

function resolve(theme, name, seen = new Set()) {
  assert.ok(!seen.has(name), `ciclo en ${name}`);
  const value = theme[name];
  assert.ok(value, `token ${name} no definido`);
  const ref = value.match(/^var\((--[a-z0-9-]+)\)$/);
  return ref ? resolve(theme, ref[1], new Set([...seen, name])) : value;
}

function rgb(hex) {
  const h = hex.replace("#", "");
  const full = h.length === 3 ? [...h].map((c) => c + c).join("") : h;
  assert.match(full, /^[0-9a-f]{6}$/i, `color no soportado: ${hex}`);
  return [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16) / 255);
}

function luminance(hex) {
  const [r, g, b] = rgb(hex).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function color(theme, spec) {
  if (typeof spec === "string") return resolve(theme, spec);
  const [over, percent, under] = spec;
  const [a, b] = [rgb(resolve(theme, over)), rgb(resolve(theme, under))];
  const hex = a.map((c, i) => Math.round((c * percent + b[i] * (100 - percent)) * 2.55).toString(16).padStart(2, "0"));
  return `#${hex.join("")}`;
}

function contrast(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

const TEXT = ["--ink", "--muted", "--accent-strong", "--success", "--warn", "--warn-strong", "--danger", "--info", "--accent-2-strong"];
const STATES = [
  ["--success", "--success-soft"],
  ["--warn-strong", "--warn-soft"],
  ["--danger", "--danger-soft"],
  ["--info", "--info-soft"],
  ["--accent-2-strong", "--accent-2-soft"],
  ["--accent-strong", "--accent-soft"],
  ["--ink", "--success-soft"],
  ["--ink", "--warn-soft"],
  ["--ink", "--danger-soft"],
  ["--ink", "--info-soft"],
  ["--accent-strong", "--warn-soft"],
  ["--accent-strong", "--danger-soft"],
];
const STRIPED_ROWS = ["--panel", "--panel-raised", "--bg"].map((under) => ["--bg-soft", 55, under]);
const ROWS = ["--ink", "--muted", "--accent-strong", "--warn", "--success", "--danger"].flatMap((fg) => [
  ...STRIPED_ROWS.map((row) => [fg, row, 4.5]),
  [fg, "--accent-soft", 4.5],
]);
const PAIRS = [
  ...ROWS,
  ["--ink", "--bg-soft", 4.5],
  ["--muted", "--panel-raised", 4.5],
  ["--warn", "--warn-soft", 4.5],
  ["--ink", ["--ink", 10, "--success-soft"], 4.5],
  ["--ink", ["--ink", 10, "--danger-soft"], 4.5],
  ["--ink", ["--ink", 10, "--info-soft"], 4.5],
  ["--ink", ["--ink", 10, "--panel-raised"], 4.5],
  ...TEXT.flatMap((fg) => [[fg, "--bg", 4.5], [fg, "--panel", 4.5], [fg, "--panel-raised", 4.5]]),
  ...STATES.map(([fg, bg]) => [fg, bg, 4.5]),
  ["--on-accent", "--accent", 4.5],
  ["--line-strong", "--panel", 3],
  ["--line-strong", "--panel-raised", 3],
  ["--line-strong", "--bg-soft", 3],
  ["--danger", "--panel-raised", 3],
  ["--danger", ["--danger", 9, "--panel-raised"], 4.5],
  ["--accent-2", "--accent-2-soft", 3],
  ["--accent", "--panel", 3],
  ["--accent-2", "--panel", 3],
  ["--warn", "--panel", 3],
  ["--success", "--panel", 3],
  ["--danger", "--panel", 3],
];

test("contraste AA de la paleta en claro y oscuro", () => {
  const failures = [];
  for (const [themeName, theme] of Object.entries(themes)) {
    for (const [fg, bg, min] of PAIRS) {
      const ratio = contrast(color(theme, fg), color(theme, bg));
      const name = typeof bg === "string" ? bg : bg.join(" ");
      if (process.env.PALETTE_REPORT) console.log(`${themeName}\t${fg} / ${name}\t${ratio.toFixed(2)}\t(${min})`);
      if (ratio < min) failures.push(`${themeName}: ${fg} sobre ${name} = ${ratio.toFixed(2)} < ${min}`);
    }
  }
  assert.deepEqual(failures, []);
});

test("--info se distingue de --accent-strong y de --accent-2", () => {
  const distance = (a, b) => Math.hypot(...rgb(a).map((c, i) => (c - rgb(b)[i]) * 255));
  const close = [];
  for (const [themeName, theme] of Object.entries(themes)) {
    for (const other of ["--accent-strong", "--accent-2"]) {
      const d = distance(resolve(theme, "--info"), resolve(theme, other));
      if (d < 50) close.push(`${themeName}: --info y ${other} a ${d.toFixed(0)}`);
    }
  }
  assert.deepEqual(close, []);
});

test("el tema oscuro redefine todo token del claro salvo los compartidos", () => {
  const dark = tokens(darkBlock.body);
  const missing = Object.keys(light).filter((name) => !SHARED_TOKENS.has(name) && !(name in dark));
  const extra = Object.keys(dark).filter((name) => !(name in light));
  assert.deepEqual({ missing, extra }, { missing: [], extra: [] });
});

const NAMED_COLORS = `
  aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue
  blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk
  crimson cyan darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta
  darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen darkslateblue
  darkslategray darkslategrey darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey
  dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray
  green greenyellow grey honeydew hotpink indianred indigo ivory khaki lavender lavenderblush
  lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow lightgray
  lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray
  lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine
  mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen
  mediumturquoise mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite navy
  oldlace olive olivedrab orange orangered orchid palegoldenrod palegreen paleturquoise
  palevioletred papayawhip peachpuff peru pink plum powderblue purple rebeccapurple red
  rosybrown royalblue saddlebrown salmon sandybrown seagreen seashell sienna silver skyblue
  slateblue slategray slategrey snow springgreen steelblue tan teal thistle tomato turquoise
  violet wheat white whitesmoke yellow yellowgreen
`.trim().split(/\s+/);
const COLOR_FUNCTION = /#[0-9a-f]{3,8}\b|\b(rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\(/i;
const NAMED_COLOR = new RegExp(String.raw`(?<![\w-])(${NAMED_COLORS.join("|")})(?![\w-])`, "i");

function colorLiterals(source) {
  const found = [];
  for (const [decl, , value] of source.matchAll(/([a-z-]+)\s*:\s*([^;{}]+)(?=[;}])/gi)) {
    const bare = value.replace(/--[\w-]+/g, "");
    if (COLOR_FUNCTION.test(bare) || NAMED_COLOR.test(bare)) found.push(decl.trim());
  }
  return found;
}

test("el detector de literales encuentra colores con y sin punto y coma", () => {
  assert.deepEqual(colorLiterals(".a { color: rebeccapurple}"), ["color: rebeccapurple"]);
  assert.deepEqual(colorLiterals(".a{color:red }"), ["color:red"]);
  assert.deepEqual(colorLiterals(".a { border: 1px solid #fff; }"), ["border: 1px solid #fff"]);
  assert.deepEqual(colorLiterals(".a { background: color(srgb 1 0 0) }"), ["background: color(srgb 1 0 0)"]);
  assert.deepEqual(colorLiterals(".a { box-shadow: 0 0 2px oklch(0.5 0.1 200); }"), ["box-shadow: 0 0 2px oklch(0.5 0.1 200)"]);
  assert.deepEqual(colorLiterals(".a:hover { color: transparent; border-color: currentColor; fill: inherit }"), []);
  assert.deepEqual(colorLiterals(".a { white-space: nowrap; color: var(--red-tone); background: color-mix(in srgb, var(--x) 9%, transparent) }"), []);
  assert.deepEqual(colorLiterals("@media (max-width: 900px) { .tan:hover { color: initial } }"), []);
});

test("no hay literales de color fuera de los bloques de tokens", () => {
  const rest = css.slice(0, lightBlock.start) + css.slice(lightBlock.end, darkBlock.start) + css.slice(darkBlock.end);
  assert.deepEqual(colorLiterals(rest), []);
});

test("toda var() usada está definida", () => {
  const defined = new Set(Object.keys(themes.oscuro));
  const used = new Set([...css.matchAll(/var\((--[a-z0-9-]+)/g)].map((m) => m[1]));
  const missing = [...used].filter((name) => !defined.has(name) && !LAYOUT_PROPERTIES.has(name));
  assert.deepEqual(missing, []);
});

test("var() no usa fallbacks de color", () => {
  const withFallback = [...css.matchAll(/var\((--[a-z0-9-]+)\s*,/g)].map((m) => m[1]).filter((name) => !LAYOUT_PROPERTIES.has(name));
  assert.deepEqual(withFallback, []);
});
