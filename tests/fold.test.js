import { test } from "node:test";
import assert from "node:assert/strict";

import { foldOpen, foldHtml, foldToggleChoice, openFold, revealFold, unseenProblems, problemFoldsToOpen, layoutProblemFold } from "../static/lib.js";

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
  assert.match(html, /^<details class="fold panel" data-fold="practice:1:quantity" open data-fold-drawn><summary>Magnitudes<\/summary><p>x<\/p><\/details>$/);
  assert.doesNotMatch(foldHtml({}, "k", { summary: "", body: "" }), / open/);
  assert.match(foldHtml({ k: false }, "k", { summary: "", body: "", force: true }), / open data-fold-drawn data-fold-forced>/);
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

test("problemFoldsToOpen: sin elección abre por tener problemas; con elección solo abre un problema nuevo", () => {
  const seen = new Map();
  const keyOf = ({ kind }) => `A:${kind}`;
  const a = [{ kind: "result", message: "faltan mensurandos" }];
  const open = (folds, practice, problems) => problemFoldsToOpen(folds, problems, unseenProblems(seen, practice, problems), keyOf);
  assert.deepEqual(open({}, "A", a), ["A:result"]);
  open({}, "B", [{ kind: "quantity", message: "falta x" }]);
  assert.deepEqual(open({}, "A", a), ["A:result"], "A, B, A sin elección: sigue abriendo por tener problemas");
  assert.deepEqual(open({ "A:result": false }, "A", a), [], "lo cerró el usuario y el problema no es nuevo");
  const more = [...a, { kind: "result", message: "otro" }];
  assert.deepEqual(open({ "A:result": false }, "A", more), ["A:result"], "un problema nuevo lo abre una vez");
});

test("layoutProblemFold: determinaciones de una parte van a Partes; sin partes, a Configuración; la serie fuera de su parte, a Magnitudes", () => {
  assert.equal(layoutProblemFold('la parte "Ajuste" tiene determinaciones pero ya no es estadística', true), "part");
  assert.equal(layoutProblemFold("tiene determinaciones pero ya no es estadística", false), "config");
  assert.equal(layoutProblemFold('tiene magnitudes por punto fuera de la parte "Serie", que es la de la serie', true), "quantity");
});

test("foldToggleChoice: guarda lo que hace el usuario e ignora el dibujo inicial y los cambios de la app", () => {
  assert.equal(foldToggleChoice(true, {}), true, "abrir con clic, teclado o buscar en la página");
  assert.equal(foldToggleChoice(false, {}), false, "cerrar");
  assert.equal(foldToggleChoice(true, { drawn: true }), null, "toggle del details dibujado abierto");
  assert.equal(foldToggleChoice(false, { drawn: true }), false, "el usuario cierra uno dibujado abierto");
  assert.equal(foldToggleChoice(false, { drawn: true, forced: true }), null, "cerrar uno forzado por la búsqueda no se recuerda");
});

test("openFold marca la apertura como dibujada y no toca uno ya abierto", () => {
  const stub = (open) => ({ open, attrs: new Set(), setAttribute(n) { this.attrs.add(n); }, hasAttribute(n) { return this.attrs.has(n); } });
  const closed = stub(false);
  openFold(closed);
  assert.equal(closed.open, true);
  assert.ok(closed.hasAttribute("data-fold-drawn"));
  const opened = stub(true);
  openFold(opened);
  assert.equal(opened.open, true);
  assert.ok(!opened.hasAttribute("data-fold-drawn"));
});

test("revealFold abre los plegables que contienen al elemento y no recuerda los forzados por la búsqueda", () => {
  const details = (key, parent, forced = false) => {
    const d = { open: false, dataset: { fold: key }, parentElement: parent, hasAttribute: (a) => forced && a === "data-fold-forced" };
    d.closest = () => d;
    return d;
  };
  const root = { closest: () => null };
  const course = details("course", root, true);
  const group = details("group", { closest: () => course });
  const row = { closest: () => group };
  const folds = {};
  revealFold(row, folds);
  assert.ok(course.open && group.open);
  assert.deepEqual(folds, { group: true });
});
