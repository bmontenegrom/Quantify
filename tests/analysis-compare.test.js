import { test } from "node:test";
import assert from "node:assert/strict";

import { referenceMarkup, measuredVsTheoreticalMarkup, pointResultsComparisonMarkup, quantitiesTableMarkup } from "../static/analysis-compare.js";

test("la comparación por corrida aplica la regla al automático y muestra lo cargado tal cual", () => {
  const analysis = { point_results: [{ symbol: "v", values: [9.81234, 2.5], u_expanded: [0.0345, null] }] };
  const html = pointResultsComparisonMarkup(analysis, [
    { symbol: "v#0", value: 9.812345 },
    { symbol: "v#1", value: 2.512345 },
  ]);
  assert.ok(html.includes("<td>9,81 ± 0,03</td><td>9,812345</td>"), html);
  assert.ok(html.includes("<td>2,5 ± ?</td><td>2,512345</td>"), html);
  assert.ok(html.includes("auto (± U (k = 2))</th>"), html);
  const sinU = pointResultsComparisonMarkup({ point_results: [{ symbol: "v", values: [2.5], u_expanded: [0] }] }, [{ symbol: "v#0", value: 2.5 }]);
  assert.ok(!sinU.includes("U (k = "), sinU);
});

test("la tabla de magnitudes muestra — como U de una magnitud sin incertidumbre", () => {
  const quantity = (symbol, u_expanded) => ({
    symbol,
    unit: "s",
    result: { n: 3, mean: 1.5, s: 0.1, u_a: 0.05, u_b: 0, u_c: 0.05, u_expanded },
  });
  const html = quantitiesTableMarkup([quantity("t_med", 0), quantity("x", 0.12)]);
  assert.ok(html.includes("<td>1,5</td>\n                <td>0,1</td>"), html);
  assert.match(html, /<td>0,05<\/td>\s*<td>—<\/td>\s*<\/tr>/);
  assert.match(html, /<td>1,50<\/td>[\s\S]*<td>0,12<\/td>\s*<\/tr>/);
});

test("medido vs teórico: factor negativo conserva U y un valor faltante muestra —", () => {
  const quantities = [
    { symbol: "I", name: "I", unit: "A", result: { mean: 2, u_expanded: 0.1 } },
    { symbol: "J", name: "J", unit: "A", result: { mean: null, u_expanded: null } },
  ];
  const derived = [
    { symbol: "I_t", unit: "A", value: -2.1, u_expanded: 0.2 },
    { symbol: "J_t", unit: "A", value: 1, u_expanded: 0.1 },
  ];
  const pairs = new Map([
    ["I_t", { with: "I", factor: -1 }],
    ["J_t", { with: "J", factor: 1 }],
  ]);
  const html = measuredVsTheoreticalMarkup(quantities, derived, pairs);
  assert.ok(html.includes("<td>-2,00 ± 0,10</td>"), html);
  assert.match(html, /<td>—<\/td>\s*<td>1,00 ± 0,10<\/td>/);
});

test("la comparación por corrida calcula Δ % salvo con automático 0", () => {
  const analysis = { point_results: [{ symbol: "v", values: [2, 0], u_expanded: [0, 0] }] };
  const html = pointResultsComparisonMarkup(analysis, [
    { symbol: "v#0", value: 2.2 },
    { symbol: "v#1", value: 0.1 },
  ]);
  assert.match(html, /<td>2,2<\/td><td>10 %<\/td>/);
  assert.match(html, /<td>0,1<\/td><td>—<\/td>/);
});

test("ν y ν_eff solo para quien revisa; ausente o NaN no muestra nada", async () => {
  const { state } = await import("../static/state.js");
  const { derivedBlockMarkup, pointResultsMarkup, aggregatesMarkup, comparisonMarkup, pointResultsComparisonMarkup } = await import("../static/analysis-compare.js");
  const q = (nu) => ({ symbol: "x", unit: "m", result: { n: 3, mean: 1, s: 0.1, u_a: 0.05, u_b: 0.01, u_c: 0.051, u_expanded: 0.1, ...(nu === undefined ? {} : { nu }) } });
  const d = (nu) => ({ symbol: "g", unit: "", formula: "x", value: 9.8, u_expanded: 0.2, has_uncertainty: true, ...(nu === undefined ? {} : { nu }) });
  const p = { symbol: "v", unit: "", values: [1, 2, 3], u_expanded: [0.1, 0.1, 0.1], nu: [4.7, null, "NaN"] };
  const views = () => ({
    quantities: quantitiesTableMarkup([q(2), q(null)], 2),
    derived: derivedBlockMarkup([d(5.9)], "M", 2),
    derivedInf: derivedBlockMarkup([d(null)], "M", 2),
    derivedNone: derivedBlockMarkup([d(undefined)], "M", 2),
    points: pointResultsMarkup([p], 2),
    aggregates: aggregatesMarkup([{ ...d(8.2), name: "G" }], 2),
    comparison: comparisonMarkup([d(3)], [{ symbol: "g", value: 9.7 }], {}, null, 2),
    pointComparison: pointResultsComparisonMarkup({ point_results: [p] }, [{ symbol: "v#0", value: 1 }]),
  });
  try {
    state.user = { role: "docente" };
    const t = views();
    assert.ok(t.quantities.includes("<th>ν</th>") && t.quantities.includes("<td>2</td>") && t.quantities.includes("<td>∞</td>"), t.quantities);
    assert.ok(!quantitiesTableMarkup([q(undefined)], 2).includes("<th>ν</th>"));
    assert.ok(t.derived.includes("ν_eff = 5<"), t.derived);
    assert.ok(t.derivedInf.includes("ν_eff = ∞<"), t.derivedInf);
    assert.ok(!t.derivedNone.includes("ν_eff"), t.derivedNone);
    assert.ok(t.points.includes("ν_eff = 4<") && t.points.includes("ν_eff = ∞<"), t.points);
    assert.equal(t.points.match(/ν_eff/g).length, 2);
    assert.ok(t.aggregates.includes("ν_eff = 8<"), t.aggregates);
    assert.ok(t.comparison.includes("ν_eff = 3<"), t.comparison);
    assert.ok(t.pointComparison.includes("ν_eff = 4<"), t.pointComparison);
    assert.ok(!derivedBlockMarkup([{ ...d(5), u_expanded: 0 }], "M", 2).includes("ν_eff"));
    assert.ok(!aggregatesMarkup([{ ...d(5), name: "G", u_expanded: 0 }], 2).includes("ν_eff"));
    assert.ok(!comparisonMarkup([{ ...d(5), u_expanded: 0 }], [{ symbol: "g", value: 9.7 }], {}, null, 2).includes("ν_eff"));
    const zeroQ = { ...q(null), result: { ...q(null).result, u_expanded: 0 } };
    assert.ok(quantitiesTableMarkup([zeroQ], 2).includes("<td>∞</td>"), "sin U muestra ν = ∞");
    const zeroP = { symbol: "v", unit: "", values: [1], u_expanded: [0], nu: [null] };
    assert.ok(!pointResultsMarkup([zeroP], 2).includes("ν_eff"));
    assert.ok(!pointResultsComparisonMarkup({ point_results: [zeroP] }, [{ symbol: "v#0", value: 1 }]).includes("ν_eff"));
    state.user = { role: "estudiante" };
    for (const [name, html] of Object.entries(views())) {
      assert.ok(!html.includes("ν"), `${name}: ${html}`);
    }
  } finally {
    state.user = null;
  }
});

test("en modo t el alumno ve U (t, p %) y ν; en modo k no ve ν", async () => {
  const { state } = await import("../static/state.js");
  const { derivedBlockMarkup } = await import("../static/analysis-compare.js");
  const q = { symbol: "x", unit: "m", result: { n: 3, mean: 1, s: 0.1, u_a: 0.05, u_b: 0.01, u_c: 0.051, u_expanded: 0.1, nu: 2 } };
  const d = { symbol: "g", unit: "", formula: "x", value: 9.8, u_expanded: 0.2, has_uncertainty: true, nu: 5.9 };
  const t = { k: 2, confidence: 95, z: 1.96 };
  try {
    state.user = { role: "estudiante" };
    const derived = derivedBlockMarkup([d, { ...d, symbol: "h", nu: undefined }], "M", t);
    assert.ok(derived.includes("U (t, 95 %)") && derived.includes(">ν = 5<"), derived);
    assert.equal(derived.match(/ν = /g).length, 1);
    assert.ok(quantitiesTableMarkup([q], t).includes("<th>ν</th>"));
    assert.ok(!derivedBlockMarkup([d], "M", { k: 2 }).includes("ν"));
    assert.ok(!quantitiesTableMarkup([q], { k: 2 }).includes("<th>ν</th>"));
  } finally {
    state.user = null;
  }
});

test("una parte en t con la práctica en k no repite lo compartido y compara con lo re-expandido", async () => {
  globalThis.window ??= { addEventListener() {}, location: { hash: "" } };
  globalThis.document ??= new Proxy({}, { get: () => () => null });
  globalThis.localStorage ??= { getItem: () => null, setItem() {} };
  const { formAnalysisMarkup } = await import("../static/analysis.js");
  const L = (u) => ({ symbol: "L", name: "L", unit: "m", result: { n: 3, mean: 1, s: 0.1, u_a: 0.05, u_b: 0, u_c: 0.1, u_expanded: u } });
  const G = (u) => ({ symbol: "G", unit: "m", formula: "x", value: 1.1, u_expanded: u, has_uncertainty: true });
  const analysis = {
    k: 2,
    quantities: [L(0.2)],
    derived: [G(0.3)],
    parts: [
      {
        title: "Parte A",
        analysis: {
          k: 2,
          confidence: 95,
          z: 1.96,
          quantities: [L(0.25), { ...L(0.1), symbol: "T", name: "T" }],
          derived: [G(0.35), { ...G(0.4), symbol: "H" }],
        },
      },
    ],
  };
  const pairs = new Map([["G", { with: "L" }], ["H", { with: "L" }]]);
  const [shared, part] = formAnalysisMarkup(analysis, pairs).split('<section class="analysis-part">').slice(1);
  assert.ok(shared.includes("U (k = 2)") && shared.includes("<td>1,00 ± 0,20</td>"), shared);
  assert.ok(part.includes("U (t, 95 %)"), part);
  const row = "<strong>L</strong> <span class=\"submission-meta\">m</span></td>\n                <td>3</td>";
  assert.ok(shared.includes(row) && !part.includes(row), part);
  assert.ok(!part.includes("1,10 ± 0,35"), part);
  const mvt = part.slice(part.indexOf("Medido vs teórico"));
  assert.equal(mvt.match(/<tr>\s*<td class="directory-primary">/g).length, 1, mvt);
  assert.ok(mvt.includes("<td>1,00 ± 0,25</td>") && mvt.includes("<td>1,1 ± 0,4</td>"), mvt);
});

test("con una parte en t, un resultado compartido se compara con el alumno una sola vez y con la U de la práctica", async () => {
  globalThis.window ??= { addEventListener() {}, location: { hash: "" } };
  globalThis.document ??= new Proxy({}, { get: () => () => null });
  globalThis.localStorage ??= { getItem: () => null, setItem() {} };
  const { state } = await import("../static/state.js");
  const { renderAnalysis } = await import("../static/analysis.js");
  const d0 = (u) => ({ symbol: "d0", unit: "m", formula: "x", value: 1.1, u_expanded: u, has_uncertainty: true, is_final: true });
  const submission = {
    id: 1,
    entry_mode: "form",
    student_results: [{ symbol: "d0", value: 1.2, u_expanded: 0.3 }, { symbol: "h", value: 2, u_expanded: 0.1 }],
    analysis: {
      k: 2,
      quantities: [],
      derived: [d0(0.3)],
      parts: [{ title: "Parte A", analysis: { k: 2, confidence: 95, z: 1.96, quantities: [], derived: [d0(0.35), { ...d0(0.4), symbol: "h", value: 2 }] } }],
    },
  };
  const definition = { results: [{ symbol: "d0", name: "d0", is_final: true }], parts: [{ id: "a", title: "Parte A" }] };
  const target = { innerHTML: "", classList: { remove() {} }, querySelector: () => null, querySelectorAll: () => [] };
  try {
    state.user = { role: "estudiante" };
    renderAnalysis(target, submission, false, definition);
  } finally {
    state.user = null;
  }
  const tables = target.innerHTML.split("<h3>Comparación: tus cálculos vs automático").slice(1).map((t) => t.slice(0, t.indexOf("</table>")));
  const d0Rows = tables.filter((t) => t.includes("<strong>d<sub>0</sub></strong>") || t.includes("<strong>d0</strong>"));
  assert.equal(d0Rows.length, 1, target.innerHTML);
  assert.ok(d0Rows[0].startsWith(" — Datos compartidos"), d0Rows[0]);
  assert.ok(d0Rows[0].includes("U (k = 2)") && d0Rows[0].includes("1,1 ± 0,3"), d0Rows[0]);
  assert.ok(!d0Rows[0].includes("0,35") && !d0Rows[0].includes("0,4"), d0Rows[0]);
  const partTable = tables.find((t) => t.startsWith(" — Parte A"));
  assert.ok(partTable && partTable.includes("U (t, 95 %)") && !partTable.includes("1,1 ± "), partTable);
});

test("con la misma cobertura, un teórico compartido emparejado con una magnitud de la parte aparece en la parte", async () => {
  globalThis.window ??= { addEventListener() {}, location: { hash: "" } };
  globalThis.document ??= new Proxy({}, { get: () => () => null });
  globalThis.localStorage ??= { getItem: () => null, setItem() {} };
  const { formAnalysisMarkup } = await import("../static/analysis.js");
  const Q = (symbol, u) => ({ symbol, name: symbol, unit: "m", result: { n: 3, mean: 1, s: 0.1, u_a: 0.05, u_b: 0, u_c: 0.1, u_expanded: u } });
  const D = (symbol, u) => ({ symbol, unit: "m", formula: "x", value: 1.1, u_expanded: u, has_uncertainty: true });
  const analysis = {
    k: 2,
    quantities: [Q("L", 0.2)],
    derived: [D("G", 0.3), D("F", 0.5)],
    parts: [{ title: "Parte A", analysis: { k: 2, quantities: [Q("T", 0.1)], derived: [] } }],
  };
  const pairs = new Map([["G", { with: "T" }], ["F", { with: "L" }]]);
  const [shared, part] = formAnalysisMarkup(analysis, pairs).split('<section class="analysis-part">').slice(1);
  const rows = (html) => (html.includes("Medido vs teórico") ? html.slice(html.indexOf("Medido vs teórico")).match(/<tr>\s*<td class="directory-primary">/g).length : 0);
  assert.equal(rows(shared), 1, shared);
  assert.equal(rows(part), 1, part);
  assert.ok(part.includes("<td>1,00 ± 0,10</td>") && part.includes("<td>1,1 ± 0,3</td>"), part);
  assert.ok(!part.includes("1,1 ± 0,5"), part);
});

test("medido vs teórico: el veredicto de compatibilidad solo lo ve quien revisa", async () => {
  const { state } = await import("../static/state.js");
  globalThis.window ??= { addEventListener() {}, location: { hash: "" } };
  globalThis.document ??= new Proxy({}, { get: () => () => null });
  globalThis.localStorage ??= { getItem: () => null, setItem() {} };
  const { formAnalysisMarkup } = await import("../static/analysis.js");
  const quantities = [{ symbol: "I", name: "I", unit: "A", result: { mean: 2, u_expanded: 0.1 } }];
  const derived = [
    { symbol: "I_t", unit: "A", value: 2.1, u_expanded: 0.2 },
    { symbol: "J_t", unit: "A", value: 1.9, u_expanded: 0.2 },
  ];
  const pairs = new Map([["I_t", { with: "I", factor: 1 }], ["J_t", { with: "I", factor: 1 }]]);
  const compatibility = {
    I_t: { statistic: -0.894, critical: 2.776, nu: 4, tails: "dos", alpha: 5, compatible: true, with: "I" },
    J_t: { statistic: 3.2, critical: 1.645, tails: "mayor", alpha: 5, compatible: false, with: "I" },
  };
  const det = { k: 2, quantities, derived: [], determinations: [{ label: "D1", quantities: [], derived: [derived[0]] }] };
  try {
    state.user = { role: "docente" };
    const html = measuredVsTheoreticalMarkup(quantities, derived, pairs, undefined, compatibility);
    assert.ok(html.includes("<th>t / crítico</th><th>Veredicto</th>"), html);
    assert.ok(html.includes("<td>-0,894 / 2,776</td><td class=\"verdict-pass\">✓ compatibles</td>"), html);
    assert.ok(html.includes("<td>3,2 / 1,645</td><td class=\"verdict-fail\">✗ no compatibles</td>"), html);
    assert.ok(html.includes("α = 5 %, dos colas / una cola (medido mayor); t = Δ/√(u₁² + u₂²); ν indefinido: crítico de la normal"), html);
    const defined = measuredVsTheoreticalMarkup(quantities, derived.slice(0, 1), pairs, undefined, compatibility);
    assert.ok(defined.includes("α = 5 %, dos colas; t = Δ/√(u₁² + u₂²)</p>"), defined);
    assert.ok(!measuredVsTheoreticalMarkup(quantities, derived, pairs).includes("Veredicto"));
    assert.ok(!measuredVsTheoreticalMarkup(quantities, derived, pairs, undefined, { I_t: { ...compatibility.I_t, with: "K" } }).includes("Veredicto"));
    const perDet = formAnalysisMarkup({ ...det, compatibility: { "I_t#1": compatibility.I_t } }, pairs);
    assert.ok(perDet.includes("verdict-pass"), perDet);
    assert.ok(!formAnalysisMarkup({ ...det, compatibility: { I_t: compatibility.I_t } }, pairs).includes("Veredicto"));
    const fail = { ...compatibility.I_t, compatible: false };
    const part = (title, map) => ({ title, analysis: { ...det, compatibility: map } });
    const parted = { k: 2, quantities: [], derived: [], compatibility: { "I_t#1": fail }, parts: [part("A", { "I_t#1": compatibility.I_t }), part("B", { "I_t#1": fail })] };
    const [a, b] = formAnalysisMarkup(parted, pairs).split('<section class="analysis-part">').slice(1);
    assert.ok(a.includes("verdict-pass") && !a.includes("verdict-fail"), a);
    assert.ok(b.includes("verdict-fail") && !b.includes("verdict-pass"), b);
    state.user = { role: "estudiante" };
    const student = measuredVsTheoreticalMarkup(quantities, derived, pairs, undefined, compatibility);
    assert.ok(student.includes("Medido vs teórico") && !student.includes("Veredicto") && !student.includes("α ="), student);
  } finally {
    state.user = null;
  }
});

test("autocomparación: veredicto de U junto al de valor", async () => {
  const { comparisonMarkup } = await import("../static/analysis-compare.js");
  const auto = [{ symbol: "Q", unit: "", value: 100, u_expanded: 2, has_uncertainty: true }];
  const html = comparisonMarkup(auto, [{ symbol: "Q", value: 101, u_expanded: 2.5 }], { Q: 5 }, null, undefined, { Q: 10 });
  assert.ok(html.includes("<th>Veredicto</th>\n            <th>Veredicto U</th>"), html);
  assert.match(html, /<td class="verdict-pass">✓<\/td>\s*<td class="verdict-fail">✗<\/td>/);
  assert.ok(!comparisonMarkup(auto, [{ symbol: "Q", value: 101, u_expanded: 2.5 }], { Q: 5 }).includes("Veredicto U"));
});

test("valor de referencia: filas de la app y del alumno, sin alumno, sin veredicto y vacío", () => {
  const compat = { statistic: 1.2, critical: 1.96, tails: "dos", alpha: 5, compatible: true };
  const html = referenceMarkup({
    g: {
      value: 9.8, u_expanded: 0.2, k: 2, level: "subgrupo",
      app: { value: 9.7, u_expanded: 0.1, deviation_pct: -1.02, compatibility: compat },
      student: { value: 10.5, u_expanded: 0.1, deviation_pct: 7.14, compatibility: { ...compat, statistic: 3.1, compatible: false } },
    },
    v: { value: 3, u_expanded: null, k: 2, level: "curso", app: { value: 3.1, u_expanded: 0, deviation_pct: 3.33, compatibility: null }, student: null },
  });
  assert.ok(html.includes("<h3>Valor de referencia</h3>"), html);
  assert.ok(html.includes("9,8 ± 0,2 (k = 2)"), html);
  assert.ok(html.includes("subgrupo"), html);
  assert.ok(html.includes("<td>-1,02 %</td><td>1,2 / 1,96</td><td class=\"verdict-pass\">✓ compatibles</td>"), html);
  assert.ok(html.includes("<td>10,5 ± 0,1</td><td>7,14 %</td><td>3,1 / 1,96</td><td class=\"verdict-fail\">✗ no compatibles</td>"), html);
  assert.match(html, /<td>3,33 %<\/td><td>—<\/td><td class="verdict-none">—<\/td>\s*<td>—<\/td><td>—<\/td><td>—<\/td><td class="verdict-none">—<\/td>/);
  assert.ok(html.includes("α = 5 %, dos colas"), html);
  const noVerdict = referenceMarkup({ v: { value: 0, u_expanded: null, k: 2, level: "curso", app: { value: 1, u_expanded: 0, deviation_pct: null, compatibility: null }, student: null } });
  assert.ok(!noVerdict.includes("α ="), noVerdict);
  assert.ok(!noVerdict.includes("verdict-pass") && !noVerdict.includes("verdict-fail"), noVerdict);
  assert.equal(referenceMarkup({}), "");
  assert.equal(referenceMarkup(undefined), "");
});

test("valor de referencia: promedio y U desconocida", () => {
  const html = referenceMarkup({
    g: {
      value: 9.8, u_expanded: null, k: 2, level: "curso", has_uncertainty: true, averaged: true,
      app: { value: 9.7, u_expanded: null, has_uncertainty: true, deviation_pct: -1.02, compatibility: null },
      student: { value: 9.75, u_expanded: null, has_uncertainty: true, deviation_pct: -0.51, compatibility: null },
    },
  });
  assert.ok(html.includes('<strong>g</strong> <span class="submission-meta">(promedio)</span>'), html);
  assert.ok(html.includes("<td>9,7 ± ?</td>") && html.includes("<td>9,75 ± ?</td>"), html);
  const exact = referenceMarkup({ z: { value: 1, u_expanded: null, k: 2, level: "curso", has_uncertainty: true, app: { value: 1.2, u_expanded: null, has_uncertainty: false, deviation_pct: 20, compatibility: null }, student: null } });
  assert.ok(exact.includes("<td>1,2</td>") && !exact.includes("(promedio)"), exact);
});
