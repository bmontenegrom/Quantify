import { test } from "node:test";
import assert from "node:assert/strict";

const { nextAttendanceOverride, shouldRestoreFocus, shownPresent, studentAttendanceHtml, focusAfterCorrection, renderAttendance, filterAttendanceRows, attendanceCellView, replaceAttendanceCell, renderAttendanceGrid, cellHtml, inFlight, attendanceKey } = await import("../static/attendance.js");
const { state } = await import("../static/state.js");

const cell = (practice_id, present, computed = false, corrected = false) => ({ practice_id, present, computed, corrected, closed: true });

test("nextAttendanceOverride invierte lo mostrado y borra el override si coincide con lo calculado", () => {
  assert.equal(nextAttendanceOverride(cell("p", true, true)), false);
  assert.equal(nextAttendanceOverride(cell("p", false, true, true)), null);
  assert.equal(nextAttendanceOverride(cell("p", null)), true);
  assert.equal(nextAttendanceOverride(cell("p", true, false, true)), null);
});

test("nextAttendanceOverride en una práctica abierta permite registrar la falta", () => {
  const open = (present, computed = false, corrected = false) => ({ ...cell("p", present, computed, corrected), closed: false });
  assert.equal(nextAttendanceOverride(open(null)), true);
  assert.equal(nextAttendanceOverride(open(true, false, true)), false);
  assert.equal(nextAttendanceOverride(open(false, false, true)), null);
  assert.equal(nextAttendanceOverride(open(false, true, true)), null);
  assert.equal(nextAttendanceOverride(cell("p", false, false, true)), true);
});

test("el ciclo de corrección no depende del filtro de cerradas: la falta corregida de una abierta se conserva", () => {
  const open = (present, corrected = present != null) => ({ ...cell("p", present, false, corrected), closed: false });
  for (const closedOnly of [true, false]) {
    assert.equal(nextAttendanceOverride(open(null), closedOnly), true);
    assert.equal(nextAttendanceOverride(open(true), closedOnly), false);
    assert.equal(nextAttendanceOverride(open(false), closedOnly), null);
  }
});

test("con el filtro apagado, la pendiente se ve ✗ pero marcada como pendiente; la falta guardada no", () => {
  const pending = { ...cell("p", null), closed: false };
  const view = attendanceCellView(pending, false);
  assert.equal(view.text, "✗");
  assert.match(view.className, /attendance-unclosed/);
  assert.match(view.title, /^Pendiente: todavía no cerró/);
  const stored = attendanceCellView({ ...cell("p", false, false, true), closed: false }, false);
  assert.doesNotMatch(stored.className, /attendance-unclosed/);
  assert.match(stored.title, /^Faltó/);
  assert.doesNotMatch(attendanceCellView(cell("p", false), false).className, /attendance-unclosed/);
  assert.doesNotMatch(attendanceCellView(pending, true).className, /attendance-unclosed/);
});

test("con el filtro de cerradas apagado, pendiente se muestra como falta", () => {
  assert.equal(shownPresent(cell("p", null), true), null);
  assert.equal(shownPresent(cell("p", null), false), false);
  assert.equal(attendanceCellView(cell("p", null), false).text, "✗");
  assert.equal(attendanceCellView(cell("p", null), true).text, "Pendiente");
  assert.match(attendanceCellView(cell("p", true, false, true)).className, /attendance-corrected/);
});

test("filterAttendanceRows: faltó a alguna, faltó a una práctica y grupo", () => {
  const student = (id, attendance) => ({ student: { id }, attendance });
  const rows = [
    student("a", [cell("p1", true), cell("p2", true)]),
    student("b", [cell("p1", false), cell("p2", true)]),
    student("c", [cell("p1", true), cell("p2", null)]),
  ];
  const ids = (filters) => filterAttendanceRows(rows, filters).map((row) => row.student.id);
  assert.deepEqual(ids({}), ["a", "b", "c"]);
  assert.deepEqual(ids({ missedAny: true }), ["b"]);
  assert.deepEqual(ids({ missedAny: true, closedOnly: false }), ["b", "c"]);
  assert.deepEqual(ids({ missedPractice: "p1" }), ["b"]);
  assert.deepEqual(ids({ missedPractice: "p2" }), []);
  assert.deepEqual(ids({ members: new Set(["a", "c"]) }), ["a", "c"]);
});

test("tras corregir la última falta, el alumno sale del filtro «faltó a alguna»", () => {
  const rows = [{ student: { id: "a" }, attendance: [cell("p1", false), cell("p2", true)] }];
  assert.equal(filterAttendanceRows(rows, { missedAny: true }).length, 1);
  replaceAttendanceCell(rows[0], cell("p1", true, false, true));
  assert.equal(filterAttendanceRows(rows, { missedAny: true }).length, 0);
  assert.equal(filterAttendanceRows(rows, { missedPractice: "p1" }).length, 0);
});

test("renderAttendanceGrid sin cursos deja el estado vacío en vez de romper", (t) => {
  const nodes = {};
  const node = (id) => (nodes[id] ??= { value: "", checked: false, innerHTML: "" });
  globalThis.document = { querySelector: (selector) => node(selector.slice(1)) };
  t.after(() => delete globalThis.document);
  state.gradebooks = [];
  renderAttendanceGrid();
  assert.match(nodes["attendance-grid"].innerHTML, /No hay cursos cargados/);
});

test("una celda pendiente cicla Pendiente → ✓ → ✗ → Pendiente", () => {
  const open = (present, corrected = present != null) => ({ ...cell("p", present, false, corrected), closed: false });
  assert.equal(nextAttendanceOverride(open(null)), true);
  assert.equal(nextAttendanceOverride(open(true)), false);
  assert.equal(nextAttendanceOverride(open(false)), null);
});

test("una celda con un pedido en curso se dibuja deshabilitada aunque la grilla se redibuje", (t) => {
  const summary = { student: { id: "u", display_name: "Ana" } };
  t.after(() => inFlight.clear());
  assert.doesNotMatch(cellHtml("c1", summary, cell("p", true), true), /disabled/);
  inFlight.add(attendanceKey("c1", "u", "p"));
  assert.match(cellHtml("c1", summary, cell("p", true), true), / disabled>/);
  assert.doesNotMatch(cellHtml("c1", summary, cell("q", true), true), /disabled/);
  assert.doesNotMatch(cellHtml("c2", summary, cell("p", true), true), /disabled/);
});

test("studentAttendanceHtml muestra Asistió, Faltó o Pendiente por práctica", () => {
  const book = { attendance_practices: [{ practice_id: "a", name: "P1" }, { practice_id: "b", name: "P2" }, { practice_id: "c", name: "P3" }] };
  const html = studentAttendanceHtml(book, { attendance: [cell("a", true), cell("b", false), { ...cell("c", null), closed: false }] });
  assert.match(html, /P1<\/td><td><span class="attendance-cell attendance-present">Asistió/);
  assert.match(html, /P2<\/td><td><span class="attendance-cell attendance-absent">Faltó/);
  assert.match(html, /P3<\/td><td><span class="attendance-cell attendance-pending">Pendiente/);
  assert.match(studentAttendanceHtml({ attendance_practices: [] }, { attendance: [] }), /Todavía no hay prácticas habilitadas\./);
});

test("focusAfterCorrection no salta a otro alumno si la fila corregida salió del filtro", (t) => {
  globalThis.CSS ??= { escape: (value) => value };
  t.after(() => delete globalThis.CSS);
  const focused = [];
  const button = { focus: () => focused.push("celda") };
  const grid = (rows) => ({ querySelector: (selector) => (rows.some((id) => selector.includes(`data-user-id="${id}"`)) ? button : null), focus: () => focused.push("grilla") });
  const gone = grid(["otro"]);
  focusAfterCorrection(gone, "p", "u");
  assert.deepEqual(focused, ["grilla"]);
  assert.equal(gone.tabIndex, -1);
  focusAfterCorrection(grid(["u"]), "p", "u");
  assert.deepEqual(focused, ["grilla", "celda"]);
});

test("renderAttendance sin cursos vacía también los filtros de grupo y práctica", (t) => {
  const nodes = {};
  const node = (id) => (nodes[id] ??= { value: "", checked: false, innerHTML: "<option>viejo</option>" });
  globalThis.document = { querySelector: (selector) => node(selector.slice(1)) };
  t.after(() => delete globalThis.document);
  state.gradebooks = [];
  renderAttendance();
  for (const id of ["attendance-course", "attendance-group", "attendance-missed-practice"]) assert.equal(nodes[id].innerHTML, "", id);
  assert.match(nodes["attendance-grid"].innerHTML, /No hay cursos cargados/);
});

test("una carga de notas iniciada antes de que termine una corrección no la pisa", async () => {
  const { correctionMark, recordCorrection, reapplyCorrections } = await import("../static/attendance.js");
  const books = () => [{ course: { id: "c1" }, students: [{ student: { id: "u" }, attendance: [cell("p", false), cell("q", true)] }] }];
  recordCorrection("c1", "u", cell("q", false, true, true));
  const since = correctionMark();
  recordCorrection("c1", "u", cell("p", true, false, true));
  const stale = books();
  reapplyCorrections(stale, since);
  assert.deepEqual(stale[0].students[0].attendance.map((c) => c.present), [true, true]);
  const fresh = books();
  reapplyCorrections(fresh, correctionMark());
  assert.deepEqual(fresh[0].students[0].attendance.map((c) => c.present), [false, true]);
});

test("shouldRestoreFocus solo devuelve el foco si sigue en la celda, la grilla o el body", () => {
  const clicked = {};
  const inside = {};
  const body = {};
  const grid = { contains: (node) => node === inside || node === grid };
  assert.equal(shouldRestoreFocus(clicked, clicked, grid, body), true);
  assert.equal(shouldRestoreFocus(inside, clicked, grid, body), true);
  assert.equal(shouldRestoreFocus(grid, clicked, grid, body), true);
  assert.equal(shouldRestoreFocus(body, clicked, grid, body), true);
  assert.equal(shouldRestoreFocus({}, clicked, grid, body), false);
});
