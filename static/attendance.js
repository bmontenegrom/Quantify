import { state } from "./state.js";
import { postJson } from "./api.js";
import { escapeHtml } from "./lib.js";
import { showToast } from "./toast.js";

export function shownPresent(cell, closedOnly = true) {
  if (cell.present != null) return cell.present;
  return closedOnly ? null : false;
}

export function nextAttendanceOverride(cell, closedOnly = true) {
  const next = shownPresent(cell, closedOnly) !== true;
  const recorded = shownPresent({ ...cell, present: cell.computed ? true : cell.closed ? false : null }, closedOnly);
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
  const label = shown === true ? "Asistió" : shown === false ? "Faltó" : "Pendiente";
  return {
    text,
    className: `attendance-cell attendance-${shown === true ? "present" : shown === false ? "absent" : "pending"}${cell.corrected ? " attendance-corrected" : ""}`,
    title: `${label}${cell.corrected ? " (corregida por un docente)" : ""}. Clic para cambiar.`,
  };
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

function cellHtml(summary, cell, closedOnly) {
  const view = attendanceCellView(cell, closedOnly);
  return `<td><button type="button" class="${view.className}" title="${escapeHtml(view.title)}" aria-label="${escapeHtml(`${summary.student.display_name}: ${view.title}`)}"
    data-user-id="${escapeHtml(summary.student.id)}" data-practice-id="${escapeHtml(cell.practice_id)}">${view.text}${cell.corrected ? `<small>corregida</small>` : ""}</button></td>`;
}

export function renderAttendance() {
  const grid = el("attendance-grid");
  const courseSelect = el("attendance-course");
  if (!state.gradebooks.length) {
    courseSelect.innerHTML = "";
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
                ${summary.attendance.map((cell) => cellHtml(summary, cell, active.closedOnly)).join("")}</tr>`,
            )
            .join("") || `<tr><td colspan="${practices.length + 1}" class="submission-meta">Ningún estudiante cumple los filtros.</td></tr>`}
        </tbody>
      </table>
    </div>
  `;
}

async function toggleCell(button) {
  const book = selectedBook();
  const summary = book.students.find((item) => item.student.id === button.dataset.userId);
  const index = summary?.attendance.findIndex((cell) => cell.practice_id === button.dataset.practiceId) ?? -1;
  if (index < 0 || button.disabled) return;
  const closedOnly = el("attendance-closed-only").checked;
  button.disabled = true;
  try {
    const cell = await postJson(`/api/academic/courses/${encodeURIComponent(book.course.id)}/attendance`, {
      practice_id: button.dataset.practiceId,
      user_id: button.dataset.userId,
      present: nextAttendanceOverride(summary.attendance[index], closedOnly),
    });
    replaceAttendanceCell(summary, cell);
    renderAttendanceGrid();
    const grid = el("attendance-grid");
    const cellSelector = `button[data-practice-id="${CSS.escape(cell.practice_id)}"]`;
    const next = grid.querySelector(`${cellSelector}[data-user-id="${CSS.escape(summary.student.id)}"]`) ?? grid.querySelector(cellSelector);
    if (next) next.focus();
    else {
      grid.tabIndex = -1;
      grid.focus();
    }
  } catch (error) {
    showToast(error.message, "error");
  } finally {
    button.disabled = false;
  }
}

if (typeof document !== "undefined" && el("attendance-view")) {
  el("attendance-course").addEventListener("change", () => {
    el("attendance-group").value = "";
    el("attendance-missed-practice").value = "";
    renderAttendance();
  });
  ["attendance-group", "attendance-missed-any", "attendance-missed-practice", "attendance-closed-only"].forEach((id) =>
    el(id).addEventListener("change", renderAttendanceGrid),
  );
  el("attendance-grid").addEventListener("click", (event) => {
    const button = event.target.closest("button[data-practice-id]");
    if (button) toggleCell(button);
  });
}
