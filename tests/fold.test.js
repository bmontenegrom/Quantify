import { test } from "node:test";
import assert from "node:assert/strict";

import { foldOpen, foldHtml, groupInOrder, swapMovePlan, unseenProblems } from "../static/lib.js";

test("foldOpen: la elección del usuario gana sobre el default; force abre sin recordar", () => {
  assert.equal(foldOpen({}, "k", { open: true }), true);
  assert.equal(foldOpen({ k: false }, "k", { open: true }), false);
  assert.equal(foldOpen({ k: true }, "k", { open: false }), true);
  const folds = { k: false };
  assert.equal(foldOpen(folds, "k", { force: true }), true);
  assert.deepEqual(folds, { k: false });
});

test("foldHtml arma un details con su clave y resumen", () => {
  const html = foldHtml({}, "practice:1:quantity", { summary: "Magnitudes", body: "<p>x</p>", open: true, className: "panel" });
  assert.match(html, /^<details class="fold panel" data-fold="practice:1:quantity" open><summary>Magnitudes<\/summary><p>x<\/p><\/details>$/);
  assert.doesNotMatch(foldHtml({}, "k", { summary: "", body: "" }), / open/);
});

test("groupInOrder agrupa por primera aparición y conserva el orden y el índice real", () => {
  const items = ["serie:a", "catedra:b", "serie:c", "unica:d", "catedra:e"];
  const groups = groupInOrder(items, (s) => s.split(":")[0]);
  assert.deepEqual(groups.map((g) => g.key), ["serie", "catedra", "unica"]);
  assert.deepEqual(groups[0].entries, [{ item: "serie:a", index: 0 }, { item: "serie:c", index: 2 }]);
  assert.deepEqual(groups[1].entries.map((e) => e.index), [1, 4]);
});

function apply(ids, plan) {
  const list = [...ids];
  for (const [id, up] of plan) {
    const i = list.indexOf(id);
    const j = up ? i - 1 : i + 1;
    [list[i], list[j]] = [list[j], list[i]];
  }
  return list;
}

test("swapMovePlan intercambia dos vecinos del mismo tipo sin mover a los demás", () => {
  const ids = ["a1", "b1", "b2", "a2", "c1"];
  assert.deepEqual(apply(ids, swapMovePlan(ids, 3, 0)), ["a2", "b1", "b2", "a1", "c1"]);
  assert.deepEqual(apply(ids, swapMovePlan(ids, 0, 3)), ["a2", "b1", "b2", "a1", "c1"]);
  assert.deepEqual(swapMovePlan(ids, 1, 2), [["b2", true]]);
  assert.deepEqual(apply(ids, swapMovePlan(ids, 2, 1)), ["a1", "b2", "b1", "a2", "c1"]);
});

test("unseenProblems recuerda por práctica: A, B y de nuevo A no repite el problema de A", () => {
  const seen = new Map();
  const a = [{ kind: "quantity", message: "falta x" }];
  const b = [{ kind: "result", message: "falta y" }];
  assert.deepEqual(unseenProblems(seen, "A", a), a);
  assert.deepEqual(unseenProblems(seen, "B", b), b);
  assert.deepEqual(unseenProblems(seen, "A", a), []);
  const more = [...a, { kind: "axes", message: "falta eje" }];
  assert.deepEqual(unseenProblems(seen, "A", more), [more[1]]);
  assert.deepEqual(unseenProblems(seen, "A", []), []);
  assert.deepEqual(unseenProblems(seen, "A", a), a, "un problema resuelto que vuelve cuenta como nuevo");
});
