import { test } from "node:test";
import assert from "node:assert/strict";

import { applyDueLock, editingLate, studentResultsLock, commitPendingDates, dirtyDates, dueGroupId, restoreDirtyDates, withDueDate, setOtherDisabled, dateToSave, invitationActionsHtml, lateDraftMessage, onDateCommit, dueLabel, longDate, shortDate, todayUy } from "../static/lib.js";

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

test("applyDueLock combina el plazo con los otros motivos de bloqueo", () => {
  const button = { disabled: false, textContent: "Entregar", dataset: {} };
  setOtherDisabled(button, true);
  applyDueLock(button, true, "Entregar");
  applyDueLock(button, false, "Entregar");
  assert.deepEqual([button.disabled, button.textContent], [true, "Entregar"]);
  setOtherDisabled(button, false);
  assert.equal(button.disabled, false);

  applyDueLock(button, true, "Entregar");
  setOtherDisabled(button, true);
  applyDueLock(button, false, "Guardar cambios");
  assert.deepEqual([button.disabled, button.textContent], [true, "Guardar cambios"]);

  setOtherDisabled(button, false);
  applyDueLock(button, true, "Entregar");
  setOtherDisabled(button, false);
  assert.deepEqual([button.disabled, button.textContent], [true, "Plazo vencido"]);
  applyDueLock(button, false, "Entregar");
  assert.deepEqual([button.disabled, button.textContent], [false, "Entregar"]);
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

test("invitationActionsHtml cambia «Aceptar» por el aviso de plazo vencido", () => {
  assert.match(invitationActionsHtml({ submission_id: "s1", late: null }), /accept-invitation-btn/);
  const late = invitationActionsHtml({ submission_id: "s1", late: "El plazo de entrega de esta práctica venció el 10/03/2026." });
  assert.doesNotMatch(late, /accept-invitation-btn/);
  assert.match(late, /venció el 10\/03\/2026/);
  assert.match(late, /decline-invitation-btn/);
});

test("lateDraftMessage agrega el aviso de borrador a los rechazos por plazo", () => {
  const late = "El plazo de entrega de esta práctica venció el 10/03/2026.";
  const full = `${late} Lo que cargaste queda guardado como borrador.`;
  assert.equal(lateDraftMessage(late), full);
  assert.equal(lateDraftMessage(full), full);
  assert.equal(lateDraftMessage("Otro error."), "Otro error.");
});

test("onDateCommit no borra la fecha mientras el campo está a medio borrar", () => {
  const handlers = {};
  const input = { value: "", defaultValue: "2026-03-10", validity: { badInput: true }, addEventListener: (type, fn) => { handlers[type] = fn; } };
  const saved = [];
  onDateCommit(input, (date) => saved.push(date));
  handlers.blur();
  input.validity.badInput = false;
  handlers.blur();
  assert.deepEqual(saved, [null]);
});

test("dueGroupId usa el grupo de la entrega en edición", () => {
  assert.equal(dueGroupId({ editingSubmissionId: null, editingGroupId: null }, "g1"), "g1");
  assert.equal(dueGroupId({ editingSubmissionId: "s1", editingGroupId: "g2" }, "g1"), "g2");
  assert.equal(dueGroupId({ editingSubmissionId: "s1", editingGroupId: null }, "g1"), "g1");
});

test("withDueDate actualiza o quita la fecha fresca del servidor", () => {
  assert.deepEqual(withDueDate({ a: "2026-03-10" }, "a", "2026-03-20"), { a: "2026-03-20" });
  assert.deepEqual(withDueDate({ a: "2026-03-10", b: "2026-03-11" }, "a", null), { b: "2026-03-11" });
  assert.deepEqual(withDueDate(undefined, "a", "2026-03-20"), { a: "2026-03-20" });
});

const fakeDate = (value, defaultValue = value) => {
  const handlers = {};
  return { value, defaultValue, type: "date", validity: { badInput: false }, handlers, addEventListener: (type, fn) => { handlers[type] = fn; } };
};
const fakeRoot = (inputs) => ({ querySelectorAll: () => inputs });

test("onDateCommit restaura el campo y avisa con un año inválido", () => {
  const input = fakeDate("0020-03-10", "2026-03-10");
  const saved = [];
  const messages = [];
  onDateCommit(input, (date) => saved.push(date), (message) => messages.push(message));
  input.handlers.blur();
  assert.equal(input.value, "2026-03-10");
  assert.deepEqual(saved, []);
  assert.deepEqual(messages, ["La fecha no es válida."]);
});

test("una fecha tipeada en A se guarda antes de Restablecer B y sobrevive al redibujo", () => {
  const a = fakeDate("2026-03-12", "2026-03-10");
  const b = fakeDate("2026-03-10");
  const saved = [];
  onDateCommit(a, (date) => saved.push(["a", date]));
  onDateCommit(b, (date) => saved.push(["b", date]));
  commitPendingDates(fakeRoot([a, b]));
  assert.deepEqual(saved, [["a", "2026-03-12"]]);

  const typing = fakeDate("2026-04-01", "2026-03-10");
  typing.key = "t";
  const kept = dirtyDates(fakeRoot([typing, a]), (input) => input.key ?? null);
  const redrawn = fakeDate("2026-03-10");
  redrawn.key = "t";
  restoreDirtyDates(fakeRoot([redrawn]), kept, (input) => input.key ?? null);
  assert.equal(redrawn.value, "2026-04-01");
  assert.equal(redrawn.defaultValue, "2026-03-10");
});

test("studentResultsLock bloquea el resultado final pasado el plazo", () => {
  const late = "El plazo de entrega de esta práctica venció el 10/03/2026.";
  assert.equal(studentResultsLock({ course_active: true }), null);
  assert.equal(studentResultsLock({ course_active: true, late }), `${late} Tu resultado final ya no se puede modificar.`);
  assert.match(studentResultsLock({ course_active: true, results_visible_to_student: true }), /habilitó los resultados/);
  assert.match(studentResultsLock({ course_active: false, late }), /archivado/);
});

test("editingLate usa el detalle fresco de la entrega en edición", () => {
  assert.equal(editingLate({ editingSubmissionId: null }, true), true);
  assert.equal(editingLate({ editingSubmissionId: "s1", editingLate: null }, true), false);
  assert.equal(editingLate({ editingSubmissionId: "s1", editingLate: "venció" }, false), true);
});
