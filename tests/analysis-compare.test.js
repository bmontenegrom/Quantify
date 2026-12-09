import { test } from "node:test";
import assert from "node:assert/strict";

import { U_LABEL } from "../static/lib.js";
import { measuredVsTheoreticalMarkup, pointResultsComparisonMarkup, quantitiesTableMarkup } from "../static/analysis-compare.js";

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
  assert.ok(!sinU.includes(U_LABEL), sinU);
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
