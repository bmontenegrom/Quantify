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
