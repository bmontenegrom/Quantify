import { test } from "node:test";
import assert from "node:assert/strict";

const element = () => ({
  addEventListener() {},
  setAttribute() {},
  appendChild() {},
  remove() {},
  querySelector: element,
  querySelectorAll: () => [],
  classList: { add() {}, remove() {}, toggle() {}, contains: () => false },
  dataset: {},
  elements: [],
  style: {},
});
globalThis.requestAnimationFrame = () => {};
globalThis.window = globalThis;
globalThis.addEventListener = () => {};
globalThis.document = { body: { ...element(), contains: () => true }, querySelector: element, querySelectorAll: () => [], addEventListener() {}, createElement: element };
const { renderStudentGradeTable, saveGradeInput } = await import("../static/gradebook.js");

test("renderStudentGradeTable marca «del informe» solo en las notas que vienen del informe", () => {
  const score = { category_id: "c", name: "Informe P1", raw_points: 7, max_points: 10, normalized_points: 7, weight_points: 10 };
  const summary = (source) => ({ totals_by_category: [{ category_id: "c", name: "Informes" }], scores: [{ ...score, source }] });
  assert.match(renderStudentGradeTable(summary("informe")), /del informe<\/small>/);
  assert.doesNotMatch(renderStudentGradeTable(summary("manual")), /del informe/);
});

test("saveGradeInput: si el guardado falla, no pisa lo que se tipeó mientras tanto", async (t) => {
  const input = { value: "7", defaultValue: "5", validity: { badInput: false }, dataset: { componentId: "c", studentId: "s" } };
  let reject;
  t.mock.method(globalThis, "fetch", () => new Promise((_, r) => (reject = r)));
  const pending = saveGradeInput(input);
  input.value = "8";
  reject(new Error("caído"));
  await pending;
  assert.equal(input.value, "8");

  const typed = { ...input, value: "7" };
  t.mock.method(globalThis, "fetch", () => Promise.reject(new Error("caído")));
  await saveGradeInput(typed);
  assert.equal(typed.value, "5");
});

test("teacherCommentMarkup: sin comentario, la nota no queda bajo «Comentario del docente»", async () => {
  const { state } = await import("../static/state.js");
  const { teacherCommentMarkup } = await import("../static/submissions.js");
  state.user = { role: "estudiante" };
  const graded = { report_grade: { raw_points: 7, max_points: 10 } };
  const bare = teacherCommentMarkup({ ...graded, teacher_comment: "" });
  assert.doesNotMatch(bare, /Comentario del docente/);
  assert.match(bare, /Informe <span class="teacher-comment-score">Nota: 7 \/ 10<\/span>/);
  assert.match(teacherCommentMarkup({ ...graded, teacher_comment: "Bien" }), /Comentario del docente <span/);
});

test("Quitar puntos: se deshabilita mientras se guarda y no cambia un comentario nulo", async (t) => {
  const { wireReviewForm } = await import("../static/submissions.js");
  let click;
  const button = { disabled: false, addEventListener: (_, handler) => (click = handler) };
  const form = { addEventListener() {}, querySelector: (selector) => (selector === "[data-clear-score]" ? button : null) };
  let body;
  let reject;
  t.mock.method(globalThis, "fetch", (_, options) => {
    body = JSON.parse(options.body);
    return new Promise((_, r) => (reject = r));
  });
  wireReviewForm(form, { id: "s1", status: "aprobada", teacher_comment: null, results_visible_to_student: false });
  const pending = click({ currentTarget: button });
  assert.equal(button.disabled, true);
  assert.equal(body.teacher_comment, null);
  assert.equal(body.score, null);
  reject(new Error("caído"));
  await pending;
  assert.equal(button.disabled, false);
});

test("renderReviewForm: los puntos aceptan el máximo del ítem aunque tenga más de dos decimales", async () => {
  const { renderReviewForm } = await import("../static/submissions.js");
  const html = renderReviewForm({ status: "aprobada", score: null, report_item: { name: "Informe", max_points: 7.333 } });
  assert.match(html, /<input name="score" type="number" min="0" max="7.333" step="any"/);
});

test("confirmRelink y confirmKindChange devuelven las notas que el docente confirmó, o null si cancela", async (t) => {
  const { confirmRelink, confirmKindChange } = await import("../static/gradebook.js");
  const book = {
    course: { id: "c" },
    categories: [{ id: "cat", kind: "informe", name: "Informes", items: [{ id: "i", name: "Informe", practice_id: "p1" }] }],
    students: [{ scores: [{ component_id: "i", raw_points: 5, source: "manual" }, { component_id: "x", raw_points: 3, source: "informe" }] }],
  };
  const relink = (practice) => ({ dataset: { itemEdit: "i" }, elements: { practice_id: { value: practice } } });
  let answer = true;
  globalThis.confirm = () => answer;
  t.after(() => delete globalThis.confirm);
  assert.equal(confirmRelink(book, relink("p1")), 0);
  assert.equal(confirmRelink(book, relink("p2")), 1);
  assert.equal(confirmRelink(book, relink("")), 0);
  const retype = { dataset: { categoryEdit: "cat" }, elements: { kind: { value: "otro" } } };
  assert.equal(confirmKindChange(book, retype), 0);
  answer = false;
  assert.equal(confirmRelink(book, relink("p2")), null);
  assert.equal(confirmKindChange(book, retype), null);
});
