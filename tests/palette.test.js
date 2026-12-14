import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const css = readFileSync(new URL("../static/app.css", import.meta.url), "utf8");

const LIGHT_SELECTOR = ":root {";
const DARK_SELECTOR = ':root[data-theme="dark"] {';
const LAYOUT_PROPERTIES = new Set(["--replicas"]);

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
];
const PAIRS = [
  ...TEXT.flatMap((fg) => [[fg, "--bg", 4.5], [fg, "--panel", 4.5], [fg, "--panel-raised", 4.5]]),
  ...STATES.map(([fg, bg]) => [fg, bg, 4.5]),
  ["--on-accent", "--accent", 4.5],
  ["--line-strong", "--panel", 3],
  ["--line-strong", "--panel-raised", 3],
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
      const ratio = contrast(resolve(theme, fg), resolve(theme, bg));
      if (process.env.PALETTE_REPORT) console.log(`${themeName}\t${fg} / ${bg}\t${ratio.toFixed(2)}\t(${min})`);
      if (ratio < min) failures.push(`${themeName}: ${fg} sobre ${bg} = ${ratio.toFixed(2)} < ${min}`);
    }
  }
  assert.deepEqual(failures, []);
});

test("los dos temas definen los mismos tokens de color nuevos", () => {
  const dark = tokens(darkBlock.body);
  for (const name of ["--info", "--info-soft", "--accent-2", "--accent-2-strong", "--accent-2-soft", "--success-soft", "--warn-soft", "--danger-soft"]) {
    assert.ok(light[name], `claro: falta ${name}`);
    assert.ok(dark[name], `oscuro: falta ${name}`);
  }
});

const NAMED_COLORS = /\b(white|black|red|green|blue|gray|grey|silver|orange|yellow|purple|pink|brown|navy|teal|cyan|magenta|lime|olive|maroon|aqua|fuchsia|indigo|violet|gold|crimson|coral|salmon|tomato)\b/i;

test("no hay literales de color fuera de los bloques de tokens", () => {
  const rest = css.slice(0, lightBlock.start) + css.slice(lightBlock.end, darkBlock.start) + css.slice(darkBlock.end);
  const found = [];
  for (const [decl, , value] of rest.matchAll(/([a-z-]+)\s*:\s*([^;{}]+);/g)) {
    if (/#[0-9a-f]{3,8}\b|\b(rgba?|hsla?|hwb|lab|lch|oklab|oklch)\(/i.test(value) || NAMED_COLORS.test(value)) found.push(decl.trim());
  }
  assert.deepEqual(found, []);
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
