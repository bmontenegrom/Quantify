import { test } from "node:test";
import assert from "node:assert/strict";

import { applyDueLock, dateToSave, onDateCommit, dueLabel, longDate, shortDate, todayUy } from "../static/lib.js";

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

test("applyDueLock solo libera lo que bloqueó el plazo", () => {
  const button = { disabled: true, textContent: "Entregando...", dataset: {} };
  applyDueLock(button, false, "Entregar");
  assert.deepEqual([button.disabled, button.textContent], [true, "Entregando..."]);
  applyDueLock(button, true, "Entregar");
  assert.deepEqual([button.disabled, button.textContent], [true, "Plazo vencido"]);
  applyDueLock(button, false, "Entregar");
  assert.deepEqual([button.disabled, button.textContent], [false, "Entregar"]);
  applyDueLock(button, false, "Entregar");
  assert.equal(button.disabled, false);
});

test("dateToSave ignora años a medio escribir y vacío limpia", () => {
  assert.equal(dateToSave("0002-03-10"), undefined);
  assert.equal(dateToSave("0202-03-10"), undefined);
  assert.equal(dateToSave("2026-03-10"), "2026-03-10");
  assert.equal(dateToSave(""), null);
});

test("onDateCommit guarda en blur o Enter, una vez y sin años a medio escribir", () => {
  const handlers = {};
  const input = { value: "2026-03-10", defaultValue: "2026-03-10", addEventListener: (type, fn) => { handlers[type] = fn; } };
  const saved = [];
  onDateCommit(input, (date) => saved.push(date));
  handlers.blur();
  input.value = "0002-03-10";
  handlers.blur();
  input.value = "2026-03-12";
  handlers.keydown({ key: "Enter", preventDefault() {} });
  handlers.blur();
  input.value = "";
  handlers.keydown({ key: "Tab", preventDefault() {} });
  handlers.blur();
  assert.deepEqual(saved, ["2026-03-12", null]);
});
