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
const { renderStudentGradeTable, saveGradeInput, gradeSavesSettled } = await import("../static/gradebook.js");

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

test("teacherCommentMarkup: el docente ve el comentario pendiente como borrador y no va al PDF", async () => {
  const { state } = await import("../static/state.js");
  const { teacherCommentMarkup } = await import("../static/submissions.js");
  state.user = { role: "docente" };
  const draft = teacherCommentMarkup({ status: "pendiente", teacher_comment: "Revisar", score: null });
  assert.match(draft, /<div class="teacher-comment" data-pdf-skip>/);
  assert.match(draft, /Comentario del docente \(borrador\)/);
  assert.match(draft, /<p class="teacher-comment-body" data-pdf-skip>Revisar<\/p>/);
  const graded = teacherCommentMarkup({ status: "pendiente", teacher_comment: "Revisar", score: 4 });
  assert.match(graded, /<div class="teacher-comment">/);
  assert.match(graded, /<span data-pdf-skip>Comentario del docente \(borrador\)<\/span> <span class="teacher-comment-score">Nota: 4<\/span>/);
  assert.match(graded, /<p class="teacher-comment-body" data-pdf-skip>/);
  const observed = teacherCommentMarkup({ status: "observada", teacher_comment: "Revisar", score: 4 });
  assert.doesNotMatch(observed, /borrador|data-pdf-skip/);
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
  const html = renderReviewForm({ id: "s1", status: "aprobada", score: null, report_item: { name: "Informe", max_points: 7.333 } });
  assert.match(html, /<input name="score" type="number" min="0" max="7.333" step="any"/);
  assert.match(html, /El estudiante ve el comentario cuando la entrega está observada o aprobada\./);
  assert.match(html, /<textarea name="teacher_comment" aria-describedby="review-comment-hint-s1">/);
  assert.match(html, /<span class="submission-meta" id="review-comment-hint-s1"/);
  const reviewed_at = "2026-01-01T00:00:00Z";
  assert.doesNotMatch(renderReviewForm({ id: "s2", status: "pendiente", reviewed_at }), /Revisada:/);
  assert.match(renderReviewForm({ id: "s3", status: "observada", reviewed_at }), /Revisada:/);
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
  const questions = { course: { id: "c" }, students: [], categories: [{ id: "q", kind: "pregunta", name: "Preguntas", items: [{ id: "a", name: "Q1", practice_id: "p1" }] }] };
  const asked = [];
  globalThis.confirm = (text) => (asked.push(text), answer);
  const requestion = (kind) => ({ dataset: { categoryEdit: "q" }, elements: { kind: { value: kind } } });
  assert.equal(confirmKindChange(questions, requestion("pregunta")), 0);
  assert.equal(asked.length, 0);
  assert.equal(confirmKindChange(questions, requestion("parcial")), null);
  answer = true;
  assert.equal(confirmKindChange(questions, requestion("parcial")), 0);
  assert.match(asked[0], /dejan de contar para la asistencia/);
  const move = { dataset: { itemEdit: "a" }, elements: { practice_id: { value: "p2" } } };
  const before = asked.length;
  assert.equal(confirmRelink(questions, move), 0);
  assert.equal(asked.length, before);
  const scored = { ...questions, students: [{ scores: [{ component_id: "a", raw_points: 4, source: "manual" }] }] };
  answer = false;
  assert.equal(confirmRelink(scored, move), null);
  assert.match(asked.at(-1), /^¿Cambiar la práctica de "Q1"\? La asistencia a esa práctica se recalcula/);
  answer = true;
  const unlink = { dataset: { itemEdit: "a" }, elements: { practice_id: { value: "" } } };
  assert.equal(confirmRelink(scored, unlink), 0);
  assert.match(asked.at(-1), /^¿Quitar la práctica/);
  assert.equal(confirmRelink(scored, { dataset: { itemEdit: "a" }, elements: { practice_id: { value: "p1" } } }), 0);
});

test("practiceOptions: preguntas aceptan archivadas y repetidas; informes solo publicadas libres", async () => {
  const { practiceOptions } = await import("../static/gradebook.js");
  const course = { practices: [
    { id: "pub", name: "Pub", status: "publicada" },
    { id: "arc", name: "Arc", status: "archivada" },
    { id: "bor", name: "Bor", status: "borrador" },
  ] };
  const schema = { course, linked: new Set(["pub"]) };
  const ids = (html) => [...html.matchAll(/value="([^"]*)"/g)].map((m) => m[1]);
  assert.deepEqual(ids(practiceOptions(schema, null, "pregunta")), ["", "pub", "arc"]);
  assert.deepEqual(ids(practiceOptions(schema, null, "informe")), [""]);
});

test("templateScale: plantilla UdelaR y 0–12 con sus cortes y desde dónde aprueban", async () => {
  const { templateScale } = await import("../static/gradebook.js");
  const udelar = templateScale("udelar");
  assert.deepEqual(udelar.map((s) => [s.label, s.min_pct, s.passing]), [
    ["Excelente", 90, true], ["Muy bueno", 75, true], ["Bueno", 60, true],
    ["Aceptable", 50, true], ["Insuficiente", 30, false], ["Muy insuficiente", 0, false],
  ]);
  const numeric = templateScale("0-12");
  assert.equal(numeric.length, 13);
  assert.deepEqual(numeric[0], { label: "12", min_pct: 95, passing: true });
  assert.deepEqual(numeric.find((s) => s.label === "3"), { label: "3", min_pct: 50, passing: true });
  assert.deepEqual(numeric.find((s) => s.label === "2"), { label: "2", min_pct: 35, passing: false });
  assert.deepEqual(numeric.at(-1), { label: "0", min_pct: 0, passing: false });
});

test("scaleText, outcomeText y missingText separan la nota del estado", async () => {
  const { scaleText, outcomeText, missingText } = await import("../static/gradebook.js");
  const summary = {
    scale_label: "Excelente", passing: true, outcome: "Reprueba",
    missing_minimums: [{ category_id: "p", name: "Parciales", min_pct: 50, pct: 40 }],
  };
  assert.equal(scaleText(summary), "Excelente (aprobatoria)");
  assert.equal(scaleText({ ...summary, scale_label: "Insuficiente", passing: false }), "Insuficiente (no aprobatoria)");
  assert.equal(outcomeText(summary), "Reprueba");
  assert.equal(missingText(summary), "Falta mínimo en Parciales (40 % de 50 %)");
  const hidden = { scale_label: null, passing: null, outcome: null, missing_minimums: [] };
  assert.equal(scaleText(hidden), "-");
  assert.equal(outcomeText(hidden), "-");
  assert.equal(missingText(hidden), "");
});

test("readListRows y listPayload: la tabla editable se manda en el orden de las filas", async () => {
  const { readListRows, listPayload } = await import("../static/gradebook.js");
  const row = (label, min_pct, passing) => ({
    querySelector: (selector) => ({
      '[name="label"]': { value: label },
      '[name="min_pct"]': { value: min_pct },
      '[name="passing"]': passing == null ? null : { checked: passing },
    })[selector],
  });
  const form = { querySelectorAll: () => [row(" Exonera ", "80"), row("Reprueba", "0")] };
  assert.deepEqual(listPayload("outcomes", readListRows(form)), [
    { label: "Exonera", min_pct: 80 },
    { label: "Reprueba", min_pct: 0 },
  ]);
  const scale = { querySelectorAll: () => [row("Bueno", "60", true), row("Malo", "0", false)] };
  assert.deepEqual(listPayload("scale", readListRows(scale)), [
    { label: "Bueno", min_pct: 60, passing: true },
    { label: "Malo", min_pct: 0, passing: false },
  ]);
});

test("courseListDrafts: el borrador de la escala de un curso no pasa a otro curso", async () => {
  const { courseListDrafts } = await import("../static/gradebook.js");
  const row = { querySelector: (selector) => ({ '[name="label"]': { value: "A" }, '[name="min_pct"]': { value: "0" } })[selector] };
  const form = (courseId, listForm) => ({ dataset: { courseId, listForm }, querySelectorAll: () => [row] });
  const scaleA = form("a", "scale");
  const outcomesA = form("a", "outcomes");
  assert.equal(courseListDrafts([scaleA, outcomesA], "b", null).size, 0);
  const same = courseListDrafts([scaleA, outcomesA], "a", outcomesA);
  assert.deepEqual([...same.keys()], ["scale"]);
  assert.deepEqual(same.get("scale"), [{ label: "A", min_pct: "0", passing: false }]);
});

test("missingText trunca el % a dos decimales para no mostrar que alcanzó el mínimo", async () => {
  const { missingText } = await import("../static/gradebook.js");
  const text = (pct) => missingText({ missing_minimums: [{ name: "P", min_pct: 50, pct }] });
  assert.equal(text(49.9996), "Falta mínimo en P (49,99 % de 50 %)");
  assert.equal(text(0.29), "Falta mínimo en P (0,29 % de 50 %)");
});

test("judgmentHtml: sin estados configurados no muestra «Estado»", async () => {
  const { judgmentHtml } = await import("../static/gradebook.js");
  const summary = { scale_label: "Bueno", passing: true, outcome: null, missing_minimums: [] };
  assert.match(judgmentHtml(summary), /Estado: <strong>-<\/strong>/);
  assert.equal(judgmentHtml(summary, false), "Nota: <strong>Bueno (aprobatoria)</strong>");
});

test("totalText trunca el % a dos decimales, igual que los mínimos", async () => {
  const { totalText, gradePct } = await import("../static/gradebook.js");
  assert.equal(totalText(18, 20, 89.9996), "18 / 20 (89,99 %)");
  assert.equal(totalText(7, 20, 35), "7 / 20 (35 %)");
  assert.equal(totalText(0, 0, null), "0 / 0");
  assert.equal(gradePct(49.9996), "49,99 %");
});

test("templateReplacesRows: la plantilla pide confirmar solo si pisa filas distintas", async () => {
  const { templateReplacesRows, templateScale } = await import("../static/gradebook.js");
  const udelar = templateScale("udelar");
  const asRows = (scale) => scale.map((s) => ({ label: s.label, min_pct: String(s.min_pct), passing: s.passing }));
  assert.equal(templateReplacesRows([], udelar), false);
  assert.equal(templateReplacesRows(asRows(udelar), udelar), false);
  assert.equal(templateReplacesRows(asRows(udelar), templateScale("0-12")), true);
  const custom = asRows(udelar);
  custom[0].label = "Sobresaliente";
  assert.equal(templateReplacesRows(custom, udelar), true);
});

test("changedMinimum solo manda min_pct si se editó", async () => {
  const { changedMinimum } = await import("../static/gradebook.js");
  const field = (value, defaultValue) => ({ type: "number", tagName: "INPUT", value, defaultValue });
  assert.deepEqual(changedMinimum(field("50", "50")), {});
  assert.deepEqual(changedMinimum(field("60", "50")), { min_pct: 60 });
  assert.deepEqual(changedMinimum(field("", "50")), { min_pct: null });
  assert.deepEqual(changedMinimum(field("", "")), {});
});

test("changedMinimum compara números, no texto", async () => {
  const { changedMinimum } = await import("../static/gradebook.js");
  const field = (value, defaultValue) => ({ type: "number", tagName: "INPUT", value, defaultValue });
  assert.deepEqual(changedMinimum(field("50.0", "50")), {});
  assert.deepEqual(changedMinimum(field("0", "")), { min_pct: 0 });
});

test("borrar preguntas vinculadas con notas avisa que se recalcula la asistencia", async () => {
  const { deleteQuestion, affectsAttendance, ATTENDANCE_NOTICE } = await import("../static/gradebook.js");
  const linked = { id: "a", name: "Q1", practice_id: "p1" };
  const loose = { id: "b", name: "Q2", practice_id: null };
  const report = { id: "r", name: "I", practice_id: "p1" };
  const book = {
    course: { id: "zz" },
    categories: [{ id: "q", kind: "pregunta", items: [linked, loose] }, { id: "i", kind: "informe", items: [report] }],
    students: [{ scores: [{ component_id: "a", raw_points: 3 }, { component_id: "b", raw_points: 2 }, { component_id: "r", raw_points: 5 }] }],
  };
  assert.equal(affectsAttendance(book, [linked, loose]), true);
  assert.equal(affectsAttendance(book, [linked]), true);
  assert.equal(affectsAttendance(book, [loose]), false);
  assert.equal(affectsAttendance(book, [report]), false);
  assert.equal(affectsAttendance({ ...book, students: [] }, [linked]), false);
  assert.equal(deleteQuestion("el ítem", 1, false, true), `¿Borrar el ítem? Se pierden 1 nota cargada. ${ATTENDANCE_NOTICE}`);
});

test("deleteQuestion antepone el aviso de resultado publicado", async () => {
  const { deleteQuestion, PUBLISHED_NOTICE } = await import("../static/gradebook.js");
  assert.equal(deleteQuestion("la categoría", 0), "¿Borrar la categoría? No tiene notas cargadas.");
  assert.equal(deleteQuestion("la categoría", 2, true), `${PUBLISHED_NOTICE} ¿Borrar la categoría? Se pierden 2 notas cargadas.`);
});

test("gradeSavesSettled espera los guardados de notas en curso", async (t) => {
  const input = { value: "7", defaultValue: "5", validity: { badInput: false }, dataset: { componentId: "c", studentId: "s" } };
  let reject;
  t.mock.method(globalThis, "fetch", () => new Promise((_, r) => (reject = r)));
  const saving = saveGradeInput(input);
  let settled = false;
  const waiting = gradeSavesSettled().then(() => (settled = true));
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(settled, false);
  reject(new Error("caído"));
  await waiting;
  assert.equal(settled, true);
  await saving;
  await gradeSavesSettled();
});

const { gradebookPdfContent } = await import("../static/pdf-gradebook.js");

const pdfBook = (categories, students) => ({ categories, outcomes: [{ label: "Exonera" }], students });
const pdfHead = (content) => content.find((node) => node.table).table.body[0].map((cell) => cell.text);
const summaryOf = (id, name, extra) => ({
  student: { id, display_name: name },
  totals_by_category: [],
  total_pct: null,
  scale_label: null,
  outcome: null,
  attendance: [],
  ...extra,
});

test("gradebookPdfContent: una columna por categoría con ítems, totales y faltas", () => {
  const content = gradebookPdfContent(
    pdfBook(
      [
        { id: "p", name: "Parciales", items: [{ id: "a" }, { id: "b" }] },
        { id: "c", name: "Concepto", items: [] },
      ],
      [
        summaryOf("s1", "Ana", {
          totals_by_category: [{ category_id: "p", points: 7.875, possible: 10, pct: 78.75 }],
          total_pct: 78.75,
          scale_label: "Bueno",
          passing: true,
          outcome: "Exonera",
          attendance: [{ present: false }, { present: true }, { present: null }],
        }),
        summaryOf("s2", "Beto"),
      ],
    ),
    [{ name: "General", members: [{ id: "s1" }] }, { name: "Grupo 2", members: [{ id: "s1" }] }],
  );
  assert.deepEqual(content[0], { text: "Libreta", style: "h2" });
  assert.deepEqual(pdfHead(content), ["Alumno", "Grupos", "Parciales", "Total", "Nota", "Estado", "Faltas"]);
  const [, ana, beto] = content[1].table.body.map((row) => row.map((cell) => cell.text));
  assert.deepEqual(ana, ["Ana", "Grupo 2", "7,875 / 10", "78,75 %", "Bueno (aprobatoria)", "Exonera", "1"]);
  assert.deepEqual(beto, ["Beto", "", "-", "-", "-", "-", "0"]);
});

test("gradebookPdfContent: sin alumnos ni categorías arma solo los encabezados", () => {
  const content = gradebookPdfContent(pdfBook([], []));
  assert.deepEqual(pdfHead(content), ["Alumno", "Grupos", "Total", "Nota", "Estado", "Faltas"]);
  assert.equal(content[1].table.body.length, 1);
  assert.deepEqual(pdfHead(gradebookPdfContent({ ...pdfBook([], []), outcomes: [] })), ["Alumno", "Grupos", "Total", "Nota", "Faltas"]);
});

test("renderGradeCourseOptions mantiene el curso elegido al recargar las opciones", async () => {
  const { state } = await import("../static/state.js");
  const { gradebookCourseFilter: select } = await import("../static/dom.js");
  Object.defineProperty(select, "innerHTML", {
    configurable: true,
    set(html) {
      this.value = /value="([^"]*)"/.exec(html)?.[1] ?? "";
    },
  });
  const { renderGradeCourseOptions } = await import("../static/gradebook.js");
  state.academic = { courses: [{ id: "a", name: "A", term: "1" }, { id: "b", name: "B", term: "1" }] };
  state.highlightedCourseId = "b";
  renderGradeCourseOptions();
  assert.equal(select.value, "b");
  state.highlightedCourseId = "borrado";
  renderGradeCourseOptions();
  assert.equal(select.value, "a");
  state.highlightedCourseId = null;
});

test("loadGrades: cada llamada recibe su respuesta y una vieja no pisa una más nueva ya aplicada", async (t) => {
  const { state } = await import("../static/state.js");
  const { loadGrades } = await import("../static/gradebook.js");
  const replies = [];
  t.mock.method(globalThis, "fetch", () => new Promise((resolve, reject) => replies.push({ resolve, reject })));
  const reply = (id) => ({ ok: true, status: 200, headers: new Headers({ "content-type": "application/json" }), json: async () => [{ course: { id }, students: [] }] });
  const ids = () => state.gradebooks.map((book) => book.course.id);
  state.user = { role: "estudiante" };

  const older = loadGrades();
  const newer = loadGrades();
  replies[1].reject(new Error("caído"));
  await assert.rejects(newer);
  replies[0].resolve(reply("viejo"));
  assert.deepEqual((await older).map((book) => book.course.id), ["viejo"]);
  assert.deepEqual(ids(), ["viejo"]);

  const first = loadGrades();
  const second = loadGrades();
  replies[3].resolve(reply("nuevo"));
  await second;
  replies[2].resolve(reply("tardío"));
  assert.deepEqual((await first).map((book) => book.course.id), ["tardío"]);
  assert.deepEqual(ids(), ["nuevo"]);
});

test("studentSheetContent pone el nombre del alumno debajo del título del curso", async () => {
  const { studentSheetContent } = await import("../static/gradebook.js");
  const node = (tag, ...childNodes) => ({
    nodeType: 1,
    tagName: tag.toUpperCase(),
    isConnected: true,
    childNodes: childNodes.map((child) => (typeof child === "string" ? { nodeType: 3, textContent: child, childNodes: [] } : child)),
    getAttribute: () => null,
    hasAttribute: () => false,
    classList: { contains: () => false },
  });
  const content = studentSheetContent(node("section", node("h3", "Física (2026)"), node("p", "7,5 / 10")), { display_name: "Ana ✅" });
  assert.deepEqual(content.map((item) => item.text), ["Física (2026)", "Alumno: Ana ✓", "7,5 / 10"]);
});

test("attendanceSavesSettled espera las correcciones de asistencia en curso", async (t) => {
  const { state } = await import("../static/state.js");
  const { saveAttendanceCell, attendanceSavesSettled } = await import("../static/attendance.js");
  globalThis.CSS ??= { escape: (value) => value };
  state.gradebooks = [{ course: { id: "c" }, students: [{ student: { id: "s" }, attendance: [{ practice_id: "p", present: null }] }] }];
  let reject;
  t.mock.method(globalThis, "fetch", () => new Promise((_, r) => (reject = r)));
  const saving = saveAttendanceCell({ disabled: false, dataset: { userId: "s", practiceId: "p" } });
  let settled = false;
  const waiting = attendanceSavesSettled().then(() => (settled = true));
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(settled, false);
  reject(new Error("caído"));
  await waiting;
  assert.equal(settled, true);
  await saving;
});

test("PDF de la entrega: solo lo traban las tareas de la entrega abierta y la generación en curso", async () => {
  const { state } = await import("../static/state.js");
  const { trackWorkspaceTask, pdfBlocked, downloadSubmissionPdf } = await import("../static/submissions.js");
  let finishA;
  let finishB;
  state.activeSubmissionId = "B";
  const a = trackWorkspaceTask("A", new Promise((resolve) => (finishA = resolve)));
  assert.equal(pdfBlocked(), false);
  const b = trackWorkspaceTask("B", new Promise((resolve) => (finishB = resolve)));
  assert.equal(pdfBlocked(), true);
  finishB();
  await b;
  await Promise.resolve();
  assert.equal(pdfBlocked(), false);

  state.activeSubmission = { practice_name: "P", group_name: "G" };
  const generating = downloadSubmissionPdf({ disabled: false });
  assert.equal(pdfBlocked(), true);
  finishA();
  await a;
  await Promise.resolve();
  assert.equal(pdfBlocked(), true);
  await generating;
  assert.equal(pdfBlocked(), false);
  state.activeSubmissionId = null;
});

test("gradebookIdle: no se redibuja la grilla con un guardado en curso o un campo de la grilla enfocado", async (t) => {
  const { gradebookIdle, saveGradeInput } = await import("../static/gradebook.js");
  const { state } = await import("../static/state.js");
  state.gradebooks = [];
  const { teacherGradebook } = await import("../static/dom.js");
  const inside = { matches: () => true };
  const outside = { matches: () => true };
  teacherGradebook.contains = (node) => node === inside;
  assert.equal(gradebookIdle(outside), true);
  assert.equal(gradebookIdle({ matches: () => false }), true);
  assert.equal(gradebookIdle(inside), false);
  let reject;
  t.mock.method(globalThis, "fetch", () => new Promise((_, r) => (reject = r)));
  const saving = saveGradeInput({ value: "7", defaultValue: "5", validity: { badInput: false }, dataset: { componentId: "c", studentId: "s" } });
  assert.equal(gradebookIdle(outside), false);
  reject(new Error("caído"));
  await saving;
  assert.equal(gradebookIdle(outside), true);
});

test("downloadSubmissionPdf: un error al armar el nombre igual libera el botón", async () => {
  const { state } = await import("../static/state.js");
  const { downloadSubmissionPdf, pdfBlocked } = await import("../static/submissions.js");
  state.activeSubmission = null;
  await downloadSubmissionPdf({ disabled: false });
  assert.equal(pdfBlocked(), false);
});
