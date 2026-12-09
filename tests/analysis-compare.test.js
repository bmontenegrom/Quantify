import { test } from "node:test";
import assert from "node:assert/strict";

import { pointResultsComparisonMarkup } from "../static/analysis-compare.js";

test("la comparación por corrida aplica la regla al automático y muestra lo cargado tal cual", () => {
  const analysis = { point_results: [{ symbol: "v", values: [9.81234, 2.5], u_expanded: [0.0345, null] }] };
  const html = pointResultsComparisonMarkup(analysis, [
    { symbol: "v#0", value: 9.812345 },
    { symbol: "v#1", value: 2.512345 },
  ]);
  assert.ok(html.includes("<td>9,81 ± 0,03</td><td>9,812345</td>"), html);
  assert.ok(html.includes("<td>2,5</td><td>2,512345</td>"), html);
});
