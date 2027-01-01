import { sideData, state } from "./state.js";
import { studentDirectory, studentWorkspace } from "./dom.js";
import { postJson } from "./api.js";
import { showToast, trackPage } from "./toast.js";
import {
  escapeHtml, format,
  studentCourses, studentGroups, studentTotals,
  availableCoursesForStudent, availableGroupsForStudent, allStudents, managesInstituteOf, mountTable, whileDisabled,
  edited, formSnapshot, restoreSnapshot, unsavedFields, markSaved, clearSent, redrawSections,
} from "./lib.js";
import { loadAcademic, refreshAcademic, refreshEnrollment, refreshSession } from "./academic.js";
import { saveGradeInput, renderKindTotals, renderGradeFields, gradeItems, refreshGradeTotals, totalText, studentPointsText, judgmentHtml, publishedNotice } from "./gradebook.js";
import { selectView } from "./navigation.js";
import { canLeaveBoard } from "./group-board.js";
import { removeGroupMember, unenrollStudent } from "./groups.js";

export function renderStudentPoints(totals) {
  if (!totals) return `<span class="submission-meta">Sin notas cargadas</span>`;
  return `
    <strong>${format(totals.points)} / ${format(totals.possible)}</strong>
    <div class="submission-meta">Puntos acumulados</div>
  `;
}

export function renderStudentDirectory() {
  if (state.side === "take" || !studentDirectory || !state.academic) return;

  const students = allStudents(state.academic).map((student) => ({
    student,
    courses: studentCourses(state.academic, student.id),
    groups: studentGroups(state.academic, student.id),
    totals: studentTotals(state.gradebooks, student.id),
  }));
  const row = ({ student, courses, groups, totals }) => `
      <tr>
        <td class="directory-primary">
          <strong>${escapeHtml(student.display_name)}</strong>
          <div class="submission-meta">${escapeHtml(student.email)}</div>
        </td>
        <td><span class="status-chip">${escapeHtml(student.role)}</span></td>
        <td>
          <strong>${courses.length}</strong>
          <div class="submission-meta">${courses.map((course) => escapeHtml(course.name)).join(", ") || "Sin cursos"}</div>
        </td>
        <td>
          <strong>${groups.length}</strong>
          <div class="submission-meta">${groups.map((group) => `${escapeHtml(group.courseName)} / ${escapeHtml(group.name)}`).join(", ") || "Sin grupos"}</div>
        </td>
        <td>
          ${renderStudentPoints(totals)}
        </td>
        <td class="directory-actions">
          <button type="button" data-student-open="overview" data-student-id="${escapeHtml(student.id)}">Editar</button>
        </td>
      </tr>`;

  mountTable(studentDirectory, state.tables, "students", students, {
    columns: [
      { label: "Estudiante", sort: (s) => s.student.display_name },
      { label: "Rol", sort: (s) => s.student.role },
      { label: "Cursos", sort: (s) => s.courses.length },
      { label: "Grupos", sort: (s) => s.groups.length },
      { label: "Puntos", sort: (s) => s.totals?.points },
      { label: "Acciones" },
    ],
    fields: (s) => [s.student.display_name, s.student.email, s.student.role, s.courses.length, ...s.courses.map((c) => c.name), s.groups.length, ...s.groups.map((g) => `${g.courseName} / ${g.name}`), s.totals ? `${format(s.totals.points)} / ${format(s.totals.possible)}` : ""],
    row,
    id: (s) => s.student.id,
    noun: ["persona", "personas"],
    empty: "No hay estudiantes cargados.",
    wire: (box) => {
      box.querySelectorAll("[data-student-open]").forEach((button) => {
        button.addEventListener("click", () => openStudentWorkspace(button.dataset.studentId, button.dataset.studentOpen));
      });
    },
  });
}

export function renderStudentProfileForm(student) {
  return `
    <form id="student-profile-form" class="detail-form detail-form-grid">
      <input name="id" type="hidden" value="${escapeHtml(student.id)}" />
      <label>
        Nombre
        <input name="display_name" value="${escapeHtml(student.display_name)}" required />
      </label>
      <label>
        Email
        <input name="email" type="email" value="${escapeHtml(student.email)}" />
      </label>
      <label>
        Cédula
        <input name="document" value="${escapeHtml(student.document)}" placeholder="1.234.567-8" />
      </label>
      <label>
        Rol
        <select name="role" required>
          ${["estudiante", "docente", "admin"]
            .map((role) => `<option value="${role}" ${role === student.role ? "selected" : ""}>${role}</option>`)
            .join("")}
        </select>
      </label>
      <div class="detail-actions">
        <button type="submit">Guardar cambios</button>
        <span class="submission-meta">${escapeHtml(state.studentActionStatus)}</span>
      </div>
    </form>
  `;
}

export function renderStudentEnrollmentPanel(student) {
  const currentCourses = studentCourses(state.academic, student.id);
  const availableCourses = availableCoursesForStudent(state.academic, student.id);
  const currentGroups = studentGroups(state.academic, student.id);
  const groupOptions = availableGroupsForStudent(state.academic, student.id).filter((group) => group.name !== "General");

  return `
    <div class="stack-form">
      <div>
        <strong>Cursos actuales</strong>
        <div class="chips">
          ${currentCourses.map((course) => `<span class="chip accent">${escapeHtml(course.name)} (${escapeHtml(course.term)})</span>${course.can_manage && course.active !== false ? `<button type="button" class="btn-danger" data-unenroll data-course-id="${escapeHtml(course.id)}">Dar de baja</button>` : ""}`).join("") || `<span class="chip">Sin cursos</span>`}
        </div>
      </div>

      ${["estudiante", "docente"].includes(student.role) ? `<form id="student-course-form" class="detail-form compact manager-only">
        <input name="student_id" type="hidden" value="${escapeHtml(student.id)}" />
        <label>
          Inscribir en curso
          <select name="course_id" ${availableCourses.length ? "" : "disabled"}>
            ${
              availableCourses.length
                ? availableCourses.map((course) => `<option value="${escapeHtml(course.id)}">${escapeHtml(course.name)} (${escapeHtml(course.term)})</option>`).join("")
                : `<option value="">Sin cursos disponibles</option>`
            }
          </select>
        </label>
        <div class="detail-actions">
          <button type="submit" ${availableCourses.length ? "" : "disabled"}>Inscribir</button>
        </div>
      </form>` : ""}

      <div>
        <strong>Grupos actuales</strong>
        <div class="stack-list">
          ${
            currentGroups.length
              ? currentGroups
                  .map(
                    (group) => `
                      <div class="inline-row">
                        <span class="chip accent">${escapeHtml(group.courseName)} - ${escapeHtml(group.name)}</span>
                        ${group.name === "General" || !group.courseActive ? "" : `<button type="button" class="btn-danger" data-remove-group-member data-group-id="${escapeHtml(group.id)}" data-student-id="${escapeHtml(student.id)}">Quitar</button>`}
                      </div>
                    `,
                  )
                  .join("")
              : `<span class="chip">Sin grupos</span>`
          }
        </div>
      </div>

      <form id="student-group-form" class="detail-form compact">
        <input name="student_id" type="hidden" value="${escapeHtml(student.id)}" />
        <label>
          Asignar a grupo
          <select name="group_id" ${groupOptions.length ? "" : "disabled"}>
            ${
              groupOptions.length
                ? groupOptions
                    .map(
                      (group) =>
                        `<option value="${escapeHtml(group.id)}">${escapeHtml(group.courseName)} (${escapeHtml(group.courseTerm)}) - ${escapeHtml(group.name)}</option>`,
                    )
                    .join("")
                : `<option value="">Sin grupos disponibles</option>`
            }
          </select>
        </label>
        <div class="detail-actions">
          <button type="submit" ${groupOptions.length ? "" : "disabled"}>Asignar grupo</button>
          <span class="submission-meta">${escapeHtml(state.studentActionStatus)}</span>
        </div>
      </form>
    </div>
  `;
}

export function renderStudentGradeEditor(student) {
  const courses = studentCourses(state.academic, student.id);
  if (courses.length === 0) {
    return `<p class="submission-meta">Sin cursos para mostrar.</p>`;
  }

  return courses
    .map((course) => {
      const book = state.gradebooks.find((item) => item.course.id === course.id);
      const summary = book?.students.find((item) => item.student.id === student.id);
      if (!book || !summary) {
        return `
          <section class="grade-course" data-grade-course="${escapeHtml(course.id)}">
            <div>
              <h4>${escapeHtml(course.name)} (${escapeHtml(course.term)})</h4>
              <p class="submission-meta">Sin notas cargadas para este curso.</p>
            </div>
          </section>
        `;
      }
      if (gradeItems(book).length === 0) {
        return `
          <section class="grade-course" data-grade-course="${escapeHtml(course.id)}">
            <div>
              <h4>${escapeHtml(course.name)} (${escapeHtml(course.term)})</h4>
              <p class="submission-meta">Este curso todavía no tiene ítems evaluables.</p>
            </div>
            ${renderKindTotals(summary)}
          </section>
        `;
      }
      return `
        <section class="grade-course" data-grade-course="${escapeHtml(course.id)}" data-grade-card="${escapeHtml(`${course.id}|${student.id}`)}">
          <div>
            <h4>${escapeHtml(course.name)} (${escapeHtml(course.term)})</h4>
            <p class="submission-meta">Total: <span data-grade-total>${totalText(summary.total_points, summary.total_possible, summary.total_pct)}</span></p>
            <p class="grade-judgment" data-grade-judgment>${judgmentHtml(summary, book.outcomes.length > 0)}</p>
            ${publishedNotice(book)}
          </div>
          ${renderKindTotals(summary)}
          ${renderGradeFields(book, summary)}
        </section>
      `;
    })
    .join("");
}

function studentGradesHtml(student) {
  return `
      <h3>Notas del estudiante</h3>
      ${renderStudentGradeEditor(student)}
  `;
}

function wireGradeInputs(panel) {
  panel.querySelectorAll(".grade-input").forEach((input) => {
    input.addEventListener("change", () => saveGradeInput(input));
  });
}

function typingGrade(panel) {
  return panel.contains(document.activeElement) || [...panel.querySelectorAll(".grade-input")].some((input) => input.validity.badInput || edited(input));
}

export function refreshStudentGrades() {
  if (state.side === "take") return;
  const student = allStudents(state.academic).find((item) => item.id === state.activeStudentId);
  const panel = studentWorkspace?.querySelector("#student-grades-panel");
  if (!student || !panel) {
    renderStudentsPage();
    return;
  }
  renderStudentDirectory();
  studentWorkspace.querySelector("[data-student-points]").textContent = studentPointsText(studentTotals(state.gradebooks, student.id));
  if (typingGrade(panel)) {
    studentCourses(state.academic, student.id).forEach((course) => refreshGradeTotals(course.id, student.id));
    return;
  }
  panel.innerHTML = studentGradesHtml(student);
  wireGradeInputs(panel);
}

const STUDENT_FORMS = ["#student-profile-form", "#student-course-form", "#student-group-form"];

export function renderStudentsPage(snapshot = unsavedFields) {
  if (state.side === "take") return;
  renderStudentDirectory();
  if (!studentWorkspace) return;

  const student = allStudents(state.academic).find((item) => item.id === state.activeStudentId);
  if (!student) {
    studentWorkspace.innerHTML = "";
    studentWorkspace.classList.add("hidden");
    studentDirectory.closest(".panel")?.classList.remove("hidden");
    return;
  }

  const typed = STUDENT_FORMS.map((selector) => snapshot(studentWorkspace.querySelector(selector)));
  const totals = studentTotals(state.gradebooks, student.id);
  const courses = studentCourses(state.academic, student.id);
  const groups = studentGroups(state.academic, student.id);
  const drawnGrades = studentWorkspace.querySelector("#student-grades-panel");
  drawnGrades?.querySelectorAll("[data-grade-course]").forEach((card) => {
    if (courses.some((course) => course.id === card.dataset.gradeCourse)) return;
    card.querySelectorAll(".grade-input").forEach((input) => (input.value = input.defaultValue));
    card.remove();
  });
  const keptGrades = drawnGrades && typingGrade(drawnGrades) ? drawnGrades : null;
  const html = `
    <div class="workspace-head">
      <div>
        <button type="button" class="back-link" id="student-workspace-back">Volver al listado</button>
        <h3>${escapeHtml(student.display_name)}</h3>
        <p class="submission-meta">${escapeHtml(student.email)} - ${escapeHtml(student.role)}</p>
      </div>
      <div class="metrics compact-metrics">
        <div class="metric">
          <div class="metric-label">Cursos</div>
          <div class="metric-value">${courses.length}</div>
        </div>
        <div class="metric">
          <div class="metric-label">Grupos</div>
          <div class="metric-value">${groups.length}</div>
        </div>
        <div class="metric">
          <div class="metric-label">Puntos</div>
          <div class="metric-value" data-student-points="${escapeHtml(student.id)}">${studentPointsText(totals)}</div>
        </div>
      </div>
    </div>

    <div class="workspace-grid">
      <section class="panel workspace-panel admin-only" id="student-profile-panel">
        <h3>Datos del estudiante</h3>
        ${renderStudentProfileForm(student)}
      </section>

      <section class="panel workspace-panel" id="student-groups-panel">
        <h3>Cursos y grupos</h3>
        ${renderStudentEnrollmentPanel(student)}
      </section>
    </div>

    <section class="panel workspace-panel" id="student-grades-panel">${studentGradesHtml(student)}</section>
  `;
  redrawSections(studentWorkspace, html, keptGrades);
  STUDENT_FORMS.forEach((selector, index) => restoreSnapshot(studentWorkspace.querySelector(selector), typed[index]));
  studentWorkspace.classList.remove("hidden");
  studentDirectory.closest(".panel")?.classList.add("hidden");

  document.querySelector("#student-workspace-back")?.addEventListener("click", closeStudentWorkspace);
  studentWorkspace.querySelector("#student-profile-form")?.addEventListener("submit", saveStudentEdit);
  studentWorkspace.querySelector("#student-course-form")?.addEventListener("submit", saveStudentEnrollment);
  studentWorkspace.querySelector("#student-group-form")?.addEventListener("submit", saveStudentGroup);
  studentWorkspace.querySelectorAll("[data-remove-group-member]").forEach((button) => {
    button.addEventListener("click", () => removeGroupMember(button.dataset.groupId, button.dataset.studentId, startAction()));
  });
  studentWorkspace.querySelectorAll("[data-unenroll]").forEach((button) => {
    button.addEventListener("click", async () => {
      const action = startAction();
      try {
        if (!(await unenrollStudent(button.dataset.courseId, student.id, student.display_name))) return;
        const message = "Estudiante dado de baja del curso";
        action.succeeded(message);
        await refreshEnrollment(message).finally(() => closeIfGone(student.id, message));
      } catch (error) {
        action.failed(error);
      }
    });
  });
  if (!keptGrades) wireGradeInputs(studentWorkspace);
}

const page = trackPage("students", () => renderStudentsPage(formSnapshot));
const startAction = () => page.startAction((text) => (state.studentActionStatus = text));

export function openStudentWorkspace(studentId, section = "overview") {
  if (!canLeaveBoard(null)) return;
  closeStudentWorkspace();
  state.activeStudentId = studentId;
  state.studentDetailSection = section;
  renderStudentsPage();
  selectView("students");
  focusStudentSection();
}

export function closeStudentWorkspace() {
  page.changeVisit();
  state.activeStudentId = null;
  state.studentDetailSection = "overview";
  state.studentActionStatus = "";
  renderStudentsPage();
}

function closeIfGone(studentId, message) {
  if (allStudents(sideData("teach").academic).some((item) => item.id === studentId)) return;
  if (state.activeStudentId === studentId) closeStudentWorkspace();
  showToast(message, "success");
}

function focusStudentSection() {
  const map = {
    overview: "#student-profile-panel",
    groups: "#student-groups-panel",
    grades: "#student-grades-panel",
  };
  const target = studentWorkspace?.querySelector(map[state.studentDetailSection] ?? map.overview);
  target?.scrollIntoView({ block: "start", behavior: "smooth" });
}

async function saveStudentEdit(event) {
  event.preventDefault();
  const payload = Object.fromEntries(new FormData(event.currentTarget).entries());
  const action = startAction();
  try {
    state.studentActionStatus = "";
    await postJson(`/api/users/${payload.id}`, {
      display_name: payload.display_name,
      email: payload.email,
      role: payload.role,
      document: payload.document,
    });
    if (action.succeeded("Cambios guardados")) markSaved(studentWorkspace.querySelector("#student-profile-form"), payload);
    await refreshAcademic("Estudiante actualizado");
    closeIfGone(payload.id, "Cambios guardados");
  } catch (error) {
    action.failed(error);
  }
}

function acceptedEnrollment(course, studentId) {
  const ask = (question, stopsManaging) => (window.confirm(question) ? { [studentId]: stopsManaging } : null);
  if (studentId === state.user.id) {
    return ask(
      `Vas a cursar «${course.name}» como estudiante: dejás de administrarlo, no vas a poder editar sus prácticas mientras el curso esté activo y otra persona tiene que darte de baja. ¿Seguimos?`,
      true,
    );
  }
  const { display_name: name, role } = allStudents(state.academic).find((item) => item.id === studentId);
  if (role !== "docente") return {};
  const stopsManaging = managesInstituteOf(state.academic, course, studentId);
  return ask(
    stopsManaging
      ? `${name} administra el instituto: mientras curse «${course.name}» deja de administrar ese curso y no va a poder editar sus prácticas. ¿Seguimos?`
      : `${name} tiene una cuenta docente: mientras curse «${course.name}» no va a poder editar las prácticas de este curso. ¿Seguimos?`,
    stopsManaging,
  );
}

async function saveStudentEnrollment(event) {
  event.preventDefault();
  const payload = Object.fromEntries(new FormData(event.currentTarget).entries());
  const button = event.currentTarget.querySelector('button[type="submit"]');
  if (!payload.course_id) return;
  const course = state.academic.courses.find((item) => item.id === payload.course_id);
  const accepted = acceptedEnrollment(course, payload.student_id);
  if (!accepted) return;
  const own = payload.student_id === state.user.id;
  const message = own ? `Ahora cursás «${course.name}»` : "Estudiante inscrito";
  const action = startAction();
  try {
    state.studentActionStatus = "";
    await whileDisabled(button, async () => {
      await postJson(`/api/academic/courses/${payload.course_id}/members`, {
        user_id: payload.student_id,
        accepted,
      }).catch(async (error) => {
        if (error.status === 409) await loadAcademic("teach", { typed: true }).catch(() => {});
        throw error;
      });
      if (action.succeeded(message)) clearSent(studentWorkspace.querySelector("#student-course-form"));
      await Promise.all([refreshEnrollment(message), own && refreshSession()]);
    });
  } catch (error) {
    action.failed(error);
  }
}

async function saveStudentGroup(event) {
  event.preventDefault();
  const payload = Object.fromEntries(new FormData(event.currentTarget).entries());
  if (!payload.group_id) return;
  const action = startAction();
  try {
    state.studentActionStatus = "";
    await postJson(`/api/academic/groups/${payload.group_id}/members`, {
      user_id: payload.student_id,
    });
    if (action.succeeded("Grupo asignado")) clearSent(studentWorkspace.querySelector("#student-group-form"));
    await refreshAcademic("Estudiante asignado a grupo");
  } catch (error) {
    action.failed(error);
  }
}
