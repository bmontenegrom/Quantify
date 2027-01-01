import { sideData, state } from "./state.js";
import { postJson } from "./api.js";
import { escapeHtml } from "./lib.js";
import { showToast } from "./toast.js";

export function shownPresent(cell, closedOnly = true) {
  if (cell.present != null) return cell.present;
  return closedOnly ? null : false;
}

export function nextAttendanceOverride(cell) {
  const recorded = cell.computed ? true : cell.closed ? false : null;
  if (recorded === null) return cell.present === null ? true : cell.present ? false : null;
  const next = cell.present !== true;
  return recorded === next ? null : next;
}

const missed = (summary, practiceId, closedOnly) =>
  summary.attendance.some((cell) => (!practiceId || cell.practice_id === practiceId) && shownPresent(cell, closedOnly) === false);

export function filterAttendanceRows(students, { members = null, missedAny = false, missedPractice = "", closedOnly = true } = {}) {
  return students.filter(
    (summary) =>
      (!members || members.has(summary.student.id)) &&
      (!missedAny || missed(summary, "", closedOnly)) &&
      (!missedPractice || missed(summary, missedPractice, closedOnly)),
  );
}

export function attendanceCellView(cell, closedOnly = true) {
  const shown = shownPresent(cell, closedOnly);
  const text = shown === true ? "✓" : shown === false ? "✗" : "Pendiente";
  const unclosed = shown === false && cell.present == null;
  const label = unclosed ? "Pendiente: todavía no cerró, cuenta como falta" : shown === true ? "Asistió" : shown === false ? "Faltó" : "Pendiente";
  return {
    text,
    className: `attendance-cell attendance-${shown === true ? "present" : shown === false ? "absent" : "pending"}${unclosed ? " attendance-unclosed" : ""}${cell.corrected ? " attendance-corrected" : ""}`,
    title: `${label}${cell.corrected ? " (corregida por un docente)" : ""}. Clic para cambiar.`,
  };
}

export function studentAttendanceHtml(book, summary) {
  if (!book.attendance_practices.length) return `<p class="submission-meta">Todavía no hay prácticas habilitadas.</p>`;
  const names = new Map(book.attendance_practices.map((p) => [p.practice_id, p.name]));
  const rows = summary.attendance.map((cell) => {
    const [label, kind] = cell.present === true ? ["Asistió", "present"] : cell.present === false ? ["Faltó", "absent"] : ["Pendiente", "pending"];
    return `<tr><td>${escapeHtml(names.get(cell.practice_id) ?? cell.practice_id)}</td><td><span class="attendance-cell attendance-${kind}">${label}</span></td></tr>`;
  });
  return `<table class="data-table student-attendance"><thead><tr><th>Práctica</th><th>Asistencia</th></tr></thead><tbody>${rows.join("")}</tbody></table>`;
}

const el = (id) => document.querySelector(`#${id}`);

export function replaceAttendanceCell(summary, cell) {
  summary.attendance = summary.attendance.map((item) => (item.practice_id === cell.practice_id ? cell : item));
}

function selectedBook() {
  const select = el("attendance-course");
  return state.gradebooks.find((book) => book.course.id === select.value) ?? state.gradebooks[0];
}

function filters(book) {
  const groupId = el("attendance-group").value;
  const group = state.academic?.courses.find((course) => course.id === book.course.id)?.groups.find((item) => item.id === groupId);
  return {
    members: group ? new Set(group.members.map((member) => member.id)) : null,
    missedAny: el("attendance-missed-any").checked,
    missedPractice: el("attendance-missed-practice").value,
    closedOnly: el("attendance-closed-only").checked,
  };
}

const options = (items, selected, empty) =>
  [`<option value="">${empty}</option>`, ...items.map(({ id, name }) => `<option value="${escapeHtml(id)}" ${id === selected ? "selected" : ""}>${escapeHtml(name)}</option>`)].join("");

export const inFlight = new Set();

export const attendanceKey = (courseId, userId, practiceId) => `${courseId}|${userId}|${practiceId}`;

export function cellHtml(courseId, summary, cell, closedOnly) {
  const view = attendanceCellView(cell, closedOnly);
  return `<td><button type="button" class="${view.className}" title="${escapeHtml(view.title)}" aria-label="${escapeHtml(`${summary.student.display_name}: ${view.title}`)}"
    data-user-id="${escapeHtml(summary.student.id)}" data-practice-id="${escapeHtml(cell.practice_id)}"${inFlight.has(attendanceKey(courseId, summary.student.id, cell.practice_id)) ? " disabled" : ""}>${view.text}${cell.corrected ? `<small>corregida</small>` : ""}</button></td>`;
}

export function renderAttendance() {
  if (state.side === "take") return;
  const grid = el("attendance-grid");
  const courseSelect = el("attendance-course");
  if (!state.gradebooks.length) {
    for (const id of ["attendance-course", "attendance-group", "attendance-missed-practice"]) el(id).innerHTML = "";
    grid.innerHTML = `<section class="detail-empty">No hay cursos cargados.</section>`;
    return;
  }
  const current = courseSelect.value || state.highlightedCourseId;
  courseSelect.innerHTML = state.gradebooks
    .map(({ course }) => `<option value="${escapeHtml(course.id)}">${escapeHtml(course.name)} (${escapeHtml(course.term)})${course.active === false ? " (archivado)" : ""}</option>`)
    .join("");
  if (state.gradebooks.some((book) => book.course.id === current)) courseSelect.value = current;
  const book = selectedBook();
  const groups = state.academic?.courses.find((course) => course.id === book.course.id)?.groups ?? [];
  const groupSelect = el("attendance-group");
  groupSelect.innerHTML = options(groups, groupSelect.value, "Todos los grupos");
  const practiceSelect = el("attendance-missed-practice");
  practiceSelect.innerHTML = options(book.attendance_practices.map((p) => ({ id: p.practice_id, name: p.name })), practiceSelect.value, "Cualquiera");
  renderAttendanceGrid();
}

export function renderAttendanceGrid() {
  const grid = el("attendance-grid");
  const book = selectedBook();
  if (!book) {
    grid.innerHTML = `<section class="detail-empty">No hay cursos cargados.</section>`;
    return;
  }
  const active = filters(book);
  const practices = book.attendance_practices;
  if (!practices.length) {
    grid.innerHTML = `<section class="detail-empty">${escapeHtml(book.course.name)} no tiene prácticas publicadas o archivadas habilitadas.</section>`;
    return;
  }
  const rows = filterAttendanceRows(book.students, active);
  grid.innerHTML = `
    <p class="submission-meta">${rows.length} de ${book.students.length} estudiantes. Clic en una celda para corregir la asistencia.</p>
    <div class="data-table-wrap">
      <table class="data-table gradebook-grid attendance-grid">
        <thead><tr><th class="grade-student-col">Estudiante</th>${practices.map((p) => `<th>${escapeHtml(p.name)}</th>`).join("")}</tr></thead>
        <tbody>
          ${rows
            .map(
              (summary) => `<tr><th scope="row" class="grade-student-col">${escapeHtml(summary.student.display_name)}<small>${escapeHtml(summary.student.email)}</small></th>
                ${summary.attendance.map((cell) => cellHtml(book.course.id, summary, cell, active.closedOnly)).join("")}</tr>`,
            )
            .join("") || `<tr><td colspan="${practices.length + 1}" class="submission-meta">Ningún estudiante cumple los filtros.</td></tr>`}
        </tbody>
      </table>
    </div>
  `;
}

export const shouldRestoreFocus = (active, clicked, grid, body) => !active || active === clicked || active === body || grid.contains(active);

const finished = new Map();
let finishedSeq = 0;

export const correctionMark = () => finishedSeq;

export function recordCorrection(courseId, userId, cell) {
  finished.set(attendanceKey(courseId, userId, cell.practice_id), { seq: ++finishedSeq, courseId, userId, cell });
}

export function reapplyCorrections(books, since) {
  for (const { seq, courseId, userId, cell } of finished.values()) {
    if (seq <= since) continue;
    const summary = books.find((book) => book.course.id === courseId)?.students.find((item) => item.student.id === userId);
    if (summary) replaceAttendanceCell(summary, cell);
  }
}

export function focusAfterCorrection(grid, practiceId, userId) {
  const same = grid.querySelector(`button[data-practice-id="${CSS.escape(practiceId)}"][data-user-id="${CSS.escape(userId)}"]`);
  if (same) return same.focus();
  grid.tabIndex = -1;
  grid.focus();
}

const findSummary = (courseId, userId) =>
  sideData("teach").gradebooks.find((book) => book.course.id === courseId)?.students.find((item) => item.student.id === userId);

const savingAttendance = new Set();

export function attendanceSavesSettled() {
  return Promise.allSettled([...savingAttendance]);
}

export async function saveAttendanceCell(button) {
  const saving = toggleCell(button);
  savingAttendance.add(saving);
  try {
    await saving;
  } finally {
    savingAttendance.delete(saving);
  }
}

async function toggleCell(button) {
  const { userId, practiceId } = button.dataset;
  const courseId = selectedBook()?.course.id;
  const key = attendanceKey(courseId, userId, practiceId);
  const current = findSummary(courseId, userId)?.attendance.find((cell) => cell.practice_id === practiceId);
  if (!current || inFlight.has(key)) return;
  inFlight.add(key);
  button.disabled = true;
  try {
    const cell = await postJson(`/api/academic/courses/${encodeURIComponent(courseId)}/attendance`, {
      practice_id: practiceId,
      user_id: userId,
      present: nextAttendanceOverride(current),
    });
    inFlight.delete(key);
    recordCorrection(courseId, userId, cell);
    const summary = findSummary(courseId, userId);
    if (summary) replaceAttendanceCell(summary, cell);
    if (selectedBook()?.course.id !== courseId) return;
    const grid = el("attendance-grid");
    const restore = shouldRestoreFocus(document.activeElement, button, grid, document.body);
    renderAttendanceGrid();
    if (restore) focusAfterCorrection(grid, practiceId, userId);
  } catch (error) {
    showToast(error.message, "error");
  } finally {
    inFlight.delete(key);
    const live = selectedBook()?.course.id === courseId && el("attendance-grid")?.querySelector(`button[data-practice-id="${CSS.escape(practiceId)}"][data-user-id="${CSS.escape(userId)}"]`);
    if (live) live.disabled = false;
  }
}

if (typeof document !== "undefined" && el("attendance-view")) {
  el("attendance-course").addEventListener("change", () => {
    el("attendance-group").value = "";
    el("attendance-missed-practice").value = "";
    renderAttendance();
  });
  ["attendance-group", "attendance-missed-any", "attendance-missed-practice", "attendance-closed-only"].forEach((id) =>
    el(id).addEventListener("change", () => el("attendance-course").value && renderAttendanceGrid()),
  );
  el("attendance-grid").addEventListener("click", (event) => {
    const button = event.target.closest("button[data-practice-id]");
    if (button) saveAttendanceCell(button);
  });
}
