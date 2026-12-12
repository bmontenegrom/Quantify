import { test } from "node:test";
import assert from "node:assert/strict";

import { regressionMarkup } from "../static/analysis-plots.js";

const base = { points: [[0, 1], [1, 3], [2, 5]], slope: 2, intercept: 1, u_slope: 0.1, u_intercept: 0.2, r_squared: 1, x_label: "x", y_label: "y" };

test("regressionMarkup muestra la U del ajuste y la total con las compartidas que incluye", () => {
  const html = regressionMarkup({ ...base, u_slope_total: 0.15, u_intercept_total: 0.25, shared: ["dx", "rho"] });
  assert.equal(html.match(/>ajuste</g).length, 2);
  assert.equal(html.match(/total \(incluye dx, rho\)/g).length, 2);
});

test("regressionMarkup sin compartidas muestra solo la U del ajuste", () => {
  const html = regressionMarkup(base);
  assert.ok(!html.includes(">ajuste<"));
  assert.ok(!html.includes("total (incluye"));
});

test("regressionMarkup muestra pendiente y ordenada con U = k·u y dice cuál es", () => {
  const html = regressionMarkup(base);
  assert.ok(html.includes("2,00 ± 0,20"));
  assert.ok(html.includes("1,0 ± 0,4"));
  assert.equal(html.match(/± U \(k = 2\)/g).length, 2);
});

test("regressionMarkup sin incertidumbre (dos puntos) no muestra la etiqueta de U", () => {
  const html = regressionMarkup({ ...base, points: [[0, 1], [1, 3]], u_slope: 0, u_intercept: 0 });
  assert.ok(!html.includes("U (k = 2)"));
});

test("regressionMarkup con U solo por las compartidas igual dice cuál es", () => {
  const html = regressionMarkup({ ...base, u_slope: 0, u_intercept: 0, u_slope_total: 0.15, u_intercept_total: 0.25, shared: ["dx"] });
  assert.equal(html.match(/± U \(k = 2\)/g).length, 2);
});

test("regressionMarkup expande pendiente y ordenada con el k del análisis", () => {
  const html = regressionMarkup(base, { k: 3 });
  assert.ok(html.includes("2,0 ± 0,3"), html);
  assert.ok(html.includes("1,0 ± 0,6"), html);
  assert.equal(html.match(/± U \(k = 3\)/g).length, 2);
});

test("regressionMarkup muestra ν_eff del ajuste y del total solo a quien revisa", async () => {
  const { state } = await import("../static/state.js");
  const reg = { ...base, u_slope_total: 0.15, u_intercept_total: 0.25, shared: ["dx"], nu_slope: 1, nu_intercept: 1.5, nu_slope_total: 7.3, nu_intercept_total: null };
  try {
    state.user = { role: "admin" };
    const html = regressionMarkup(reg);
    assert.equal(html.match(/ν_eff = 1</g).length, 2);
    assert.ok(html.includes("ν_eff = 7<") && html.includes("ν_eff = ∞<"), html);
    assert.ok(!regressionMarkup(base).includes("ν_eff"));
    const zero = regressionMarkup({ ...reg, u_slope: 0, u_intercept: 0, u_slope_total: 0, u_intercept_total: 0 });
    assert.ok(!zero.includes("ν_eff"), zero);
    state.user = { role: "estudiante" };
    assert.ok(!regressionMarkup(reg).includes("ν"));
  } finally {
    state.user = null;
  }
});

test("regressionMarkup en modo t usa las U del motor, muestra ν a todos y las barras con z", () => {
  const reg = {
    ...base,
    u_slope_expanded: 0.43,
    u_intercept_expanded: 0.86,
    nu_slope: 1,
    u_points: [[0, 0.1], [0, 0.1], [0, 0.1]],
  };
  const html = regressionMarkup(reg, { k: 2, confidence: 95, z: 1.96 });
  assert.ok(html.includes("2,0 ± 0,4"), html);
  assert.ok(html.includes("1,0 ± 0,9"), html);
  assert.equal(html.match(/± U \(t, 95 %\)/g).length, 2);
  assert.ok(html.includes(">ν = 1<"), html);
  assert.ok(html.includes("Barras de error: ± U (95 %, ν = ∞)."), html);
  const k = regressionMarkup({ ...base, u_points: reg.u_points }, { k: 3 });
  assert.ok(k.includes("2,0 ± 0,3") && k.includes("Barras de error: ± U (k = 3)."), k);
});

test("regressionMarkup sin weighted no cambia; con weighted rotula el ajuste y muestra χ²", () => {
  const plain = regressionMarkup(base);
  assert.equal(regressionMarkup({ ...base, weighted: false }), plain);
  assert.ok(!plain.includes("ponderado") && !plain.includes("χ²"));
  const html = regressionMarkup({ ...base, weighted: true, chi_squared: 4.131, chi_squared_dof: 4 });
  assert.ok(html.includes("Ajuste ponderado (1/u_y²): χ² = 4,131 (ν = 4)."), html);
  const two = regressionMarkup({ ...base, weighted: true });
  assert.ok(two.includes("Ajuste ponderado (1/u_y²).") && !two.includes("χ²"), two);
  const shared = regressionMarkup({ ...base, weighted: true, shared: ["rho"], u_slope_total: 0.15, u_intercept_total: 0.25 });
  assert.ok(shared.includes("las barras de error incluyen además rho"), shared);
});
