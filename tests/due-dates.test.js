import { test } from "node:test";
import assert from "node:assert/strict";

import { dueLabel, longDate, shortDate, todayUy } from "../static/lib.js";

test("todayUy usa UTC−3", () => {
  assert.equal(todayUy(Date.UTC(2026, 2, 11, 2, 59, 59)), "2026-03-10");
  assert.equal(todayUy(Date.UTC(2026, 2, 11, 3, 0, 0)), "2026-03-11");
});

test("shortDate y longDate", () => {
  assert.equal(shortDate("2026-03-10"), "10/03");
  assert.equal(longDate("2026-03-10"), "martes 10/03");
  assert.equal(longDate("2026-03-15"), "domingo 15/03");
});

test("dueLabel vale todo el día de la fecha máxima", () => {
  assert.equal(dueLabel("2026-03-10", "2026-03-10"), "Entrega hasta: martes 10/03");
  assert.equal(dueLabel("2026-03-10", "2026-03-11"), "Plazo vencido");
  assert.equal(dueLabel(null, "2026-03-11"), "");
});
