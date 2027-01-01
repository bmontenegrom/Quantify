import { sideData, state } from "./state.js";
import { canLeaveBoard } from "./group-board.js";
import { adminStatus, courseCatalog, courseWorkspace } from "./dom.js";
import { deleteJson, downloadFile, fetchJson, postForm, postJson } from "./api.js";
import { availableCourseTeachers, enrolledTeachers, importQuestion, importedText, teacherView, courseExportUrl, whileDisabled, changedCheckbox, escapeHtml, foldHtml, unsavedFields, keepTyped, restoreSnapshot, markSaved, clearSent, clearChoice, inheritedReference, mergeDefinitions, referenceNumber, revealFold, subgroupLabel, formatSymbolHtml, unitHtml, resetTableSearch, tableQuery, wireFolds, groupScheduleFields, groupSchedulePayload, renderGroupSchedule, shortDate, onDateCommit, commitPendingDates, dirtyDates, restoreDirtyDates } from "./lib.js";
import { RELOAD_FAILED, afterSaving, showError, showToast, toastIfAway } from "./toast.js";
import { refreshAcademic, refreshEnrollment, refreshSession } from "./academic.js";
import { selectView } from "./navigation.js";
import { groupMembersHtml, openGroupWorkspace, renderGroupDirectory, unenrollStudent } from "./groups.js";
import { gradeSavesSettled } from "./gradebook.js";
import { attendanceSavesSettled } from "./attendance.js";
import { downloadGradebookPdf } from "./pdf-gradebook.js";

document.querySelector("#course-create-form")?.addEventListener("submit", async (event) => {
  event.preventDefault();
  const form = event.currentTarget;
  try {
    const course = await postJson("/api/academic/courses", Object.fromEntries(new FormData(form).entries()));
    form.reset();
    form.closest("details")?.removeAttribute("open");
    state.activeCourseId = course.id;
    courseWorkspace.innerHTML = "";
    state.courseActionStatus = "Curso creado";
    try {
      await refreshAcademic("Curso creado");
    } catch (error) {
      if (state.activeCourseId === course.id) {
        state.activeCourseId = null;
        state.courseActionStatus = "";
      }
      redrawCourses();
      courseListFailed(`Curso creado, pero no se pudo actualizar la lista: ${error.message}`);
    }
  } catch (error) {
    courseListFailed(error.message);
  }
});

function courseListFailed(message) {
  adminStatus.textContent = message;
  toastIfAway("courses", message);
}

const redrawCourses = () => keepTyped(document.querySelector("#courses-view"), renderCoursesPage);

function courseActionFailed(message) {
  state.courseActionStatus = message;
  redrawCourses();
  toastIfAway("courses", message);
}

function institutes() {
  return state.academic?.institutes ?? [];
}

function managedInstitutes() {
  return institutes().filter((institute) => institute.can_manage);
}

function instituteOptions(list) {
  return list.map((i) => `<option value="${escapeHtml(i.id)}">${escapeHtml(i.name)}</option>`).join("");
}

function renderCourseCreate() {
  const panel = document.querySelector("#course-create-panel");
  if (!panel) return;
  const managed = managedInstitutes();
  panel.classList.toggle("hidden", managed.length === 0);
  const select = panel.querySelector('select[name="institute_id"]');
  const current = select.value;
  select.innerHTML = instituteOptions(managed);
  if (managed.some((i) => i.id === current)) select.value = current;
  else if (current || select.required) {
    if (current) select.form.reset();
    if (managed.length > 1) clearChoice(select);
  }
  panel.querySelector("#course-institute-field").classList.toggle("hidden", managed.length < 2);
}

function renderInstitute(institute, isAdmin) {
  const inInstitute = new Set(institute.staff.map((member) => member.id));
  const available = (state.academic?.teachers ?? []).filter((teacher) => !inInstitute.has(teacher.id));
  const rows = institute.staff.map(
    (member) => `
      <tr>
        <td class="directory-primary"><strong>${escapeHtml(member.display_name)}</strong> <span class="submission-meta">${escapeHtml(member.email)}</span></td>
        <td><span class="status-chip">${member.manager ? "Administra el instituto" : "Docente"}</span></td>
        <td class="directory-actions">
          ${isAdmin ? `<button type="button" data-institute-manager data-manager="${member.manager}" data-user-id="${escapeHtml(member.id)}">${member.manager ? "Quitar administración" : "Hacer administrador"}</button>` : ""}
          ${isAdmin || !member.manager ? `<button type="button" class="btn-danger" data-institute-remove data-user-id="${escapeHtml(member.id)}">Quitar</button>` : ""}
        </td>
      </tr>
    `,
  );
  return `
    <details class="add-panel" data-institute-id="${escapeHtml(institute.id)}"${state.openInstituteId === institute.id ? " open" : ""}>
      <summary>${escapeHtml(institute.name)} <span class="submission-meta">${institute.staff.length} docentes</span></summary>
      ${
        isAdmin
          ? `<form data-institute-rename class="detail-form compact">
              <label>Nombre <input name="name" value="${escapeHtml(institute.name)}" required /></label>
              <div class="detail-actions"><button type="submit">Guardar</button></div>
            </form>`
          : ""
      }
      ${
        rows.length
          ? `<div class="data-table-wrap"><table class="data-table"><tbody>${rows.join("")}</tbody></table></div>`
          : `<p class="submission-meta">El instituto no tiene docentes.</p>`
      }
      <form data-institute-add class="detail-form compact">
        <label>
          Agregar docente
          <select name="user_id" ${available.length ? "" : "disabled"}>
            ${
              available.length
                ? available.map((teacher) => `<option value="${escapeHtml(teacher.id)}">${escapeHtml(teacher.display_name)}</option>`).join("")
                : `<option value="">Sin docentes disponibles</option>`
            }
          </select>
        </label>
        ${isAdmin ? `<label class="checkbox-field"><input type="checkbox" name="manager" /> Administra el instituto</label>` : ""}
        <div class="detail-actions">
          <button type="submit" ${available.length ? "" : "disabled"}>Agregar</button>
        </div>
      </form>
    </details>
  `;
}

function renderInstitutePanel() {
  const panel = document.querySelector("#institute-panel");
  if (!panel) return;
  const isAdmin = state.user?.role === "admin";
  const managed = managedInstitutes();
  panel.classList.toggle("hidden", Boolean(state.activeCourseId) || (!isAdmin && managed.length === 0));
  panel.innerHTML = `
    <div class="list-head">
      <h3>Institutos</h3>
      <span id="institute-status" class="submission-meta">${escapeHtml(state.instituteStatus)}</span>
    </div>
    <p class="submission-meta">Quien administra un instituto crea sus cursos, elige a sus docentes y edita sus prácticas.</p>
    ${managed.map((institute) => renderInstitute(institute, isAdmin)).join("")}
    ${
      isAdmin
        ? `<form id="institute-create-form" class="detail-form compact">
            <label>Nuevo instituto o cátedra <input name="name" required placeholder="Instituto de Física" /></label>
            <div class="detail-actions"><button type="submit">Crear</button></div>
          </form>`
        : ""
    }
  `;
  panel.querySelector("#institute-create-form")?.addEventListener("submit", (event) => {
    event.preventDefault();
    const name = new FormData(event.currentTarget).get("name");
    const form = event.currentTarget;
    changeInstitute("/api/academic/institutes", { name }, "Instituto creado", () => clearSent(form));
  });
  panel.querySelectorAll("[data-institute-id]").forEach((box) => {
    const id = box.dataset.instituteId;
    const url = `/api/academic/institutes/${encodeURIComponent(id)}`;
    box.addEventListener("toggle", () => {
      if (box.open) state.openInstituteId = id;
      else if (state.openInstituteId === id) state.openInstituteId = null;
    });
    box.querySelector("[data-institute-rename]")?.addEventListener("submit", (event) => {
      event.preventDefault();
      const form = event.currentTarget;
      const body = { name: new FormData(form).get("name") };
      changeInstitute(url, body, "Instituto renombrado", () => markSaved(form, body));
    });
    box.querySelector("[data-institute-add]")?.addEventListener("submit", (event) => {
      event.preventDefault();
      const form = event.currentTarget;
      const data = new FormData(form);
      changeInstitute(`${url}/staff`, { user_id: data.get("user_id"), manager: data.get("manager") === "on" }, "Docente agregado al instituto", () => clearSent(form));
    });
    box.querySelectorAll("[data-institute-remove]").forEach((button) => {
      button.addEventListener("click", () => changeInstitute(`${url}/staff/remove`, { user_id: button.dataset.userId }, "Docente quitado del instituto"));
    });
    box.querySelectorAll("[data-institute-manager]").forEach((button) => {
      const manager = button.dataset.manager !== "true";
      button.addEventListener("click", () =>
        changeInstitute(`${url}/staff`, { user_id: button.dataset.userId, manager }, manager ? "Ahora administra el instituto" : "Ya no administra el instituto"),
      );
    });
  });
}

async function changeInstitute(url, body, done, settleForm = () => {}) {
  try {
    state.instituteStatus = "";
    await postJson(url, body);
    settleForm();
    await afterSaving(refreshAcademic(done));
  } catch (error) {
    state.instituteStatus = error.message;
    redrawCourses();
    toastIfAway("courses", error.message);
    window.setTimeout(() => {
      if (state.instituteStatus !== error.message) return;
      state.instituteStatus = "";
      const status = document.querySelector("#institute-status");
      if (status) status.textContent = "";
    }, 4000);
  }
}

export function renderCoursesPage() {
  if (state.side === "take") return;
  renderCourseCreate();
  renderInstitutePanel();
  renderCourseDirectory(state.academic?.courses ?? []);
  if (!courseWorkspace) return;

  const course = state.academic?.courses.find((item) => item.id === state.activeCourseId);
  if (!course) {
    courseWorkspace.innerHTML = "";
    courseWorkspace.classList.add("hidden");
    courseCatalog.closest(".panel")?.classList.remove("hidden");
    return;
  }

  const drawnProfile = courseWorkspace.querySelector("#course-profile-form");
  const typed = drawnProfile?.elements.id.value === course.id ? unsavedFields(drawnProfile) : [];
  courseWorkspace.toggleAttribute("data-can-manage", Boolean(course.can_manage));
  courseWorkspace.toggleAttribute("data-archived", course.active === false);
  wireFolds(courseWorkspace, state.folds);
  courseWorkspace.innerHTML = `
    <div class="workspace-head">
      <div>
        <button type="button" class="back-link" id="course-workspace-back">Volver al listado</button>
        <h3>${escapeHtml(course.name)}${course.active === false ? ` <span class="chip">Archivado</span>` : ""}</h3>
        <p class="submission-meta">${escapeHtml(course.term)}</p>
        ${course.active === false ? `<p class="submission-meta">Curso archivado: solo se puede corregir. Reactivalo para hacer cambios.</p>` : ""}
      </div>
      <div class="metrics compact-metrics">
        <div class="metric">
          <div class="metric-label">Estudiantes</div>
          <div class="metric-value">${course.members.length}</div>
        </div>
        <div class="metric">
          <div class="metric-label">Grupos</div>
          <div class="metric-value">${course.groups.length}</div>
        </div>
        <div class="metric">
          <div class="metric-label">Practicas</div>
          <div class="metric-value">${course.practices.length}</div>
        </div>
      </div>
    </div>

    <section class="panel workspace-panel manager-only">
      <h3>Datos del curso</h3>
      ${renderCourseProfileForm(course)}
    </section>

    ${
      teacherView(state)
        ? `<section class="panel workspace-panel" id="course-export">
            <h3>Exportar</h3>
            <p class="submission-meta">CSV para abrir en Excel o LibreOffice, y la libreta en PDF.</p>
            <div class="detail-actions">
              <button type="button" data-export-url="${escapeHtml(courseExportUrl(course.id, "libreta"))}">Descargar libreta (CSV)</button>
              <button type="button" data-export-url="${escapeHtml(courseExportUrl(course.id, "entregas"))}">Descargar entregas (CSV)</button>
              <button type="button" id="course-export-pdf">Descargar libreta (PDF)</button>
            </div>
          </section>`
        : ""
    }

    ${courseFold(course, "group", "Nuevo grupo", "", renderCourseGroupForm(course), "manager-only open-only")}

    ${courseFold(course, "staff", "Personal docente", `${course.staff.length} ${course.staff.length === 1 ? "docente" : "docentes"}`, renderCourseStaffPanel(course))}

    ${courseFold(
      course,
      "import",
      "Importar inscriptos",
      "",
      `<div data-keep-whole>
      <p class="submission-meta">ODS de bedelía (Horario, Documento y Nombre). Cada horario es un grupo; los alumnos nuevos entran con su cédula como usuario y clave. Una cuenta docente que no sea del personal del curso se inscribe como estudiante.</p>
      <form id="course-import-form" class="detail-form compact">
        <label>
          Archivo
          <input name="file" type="file" accept=".ods,application/vnd.oasis.opendocument.spreadsheet" required />
        </label>
        <div class="detail-actions">
          <button type="submit">Vista previa</button>
        </div>
      </form>
      <div id="course-import-report">${renderImportReport(state.importReport?.courseId === course.id ? state.importReport.report : null)}</div>
      </div>`,
      "manager-only open-only",
    )}

    <section class="panel workspace-panel group-profile-panel">
      <h3>Practicas habilitadas</h3>
      ${renderCoursePracticesPanel(course)}
    </section>

    <section class="panel workspace-panel">
      <h3>Grupos del curso</h3>
      ${renderCourseGroupsTable(course)}
    </section>
  `;

  restoreSnapshot(courseWorkspace.querySelector("#course-profile-form"), typed);
  courseWorkspace.classList.remove("hidden");
  courseCatalog.closest(".panel")?.classList.add("hidden");
  courseWorkspace.querySelector("#course-workspace-back")?.addEventListener("click", closeCourseWorkspace);
  courseWorkspace.querySelectorAll("[data-export-url]").forEach((button) => {
    button.addEventListener("click", () =>
      whileDisabled(button, async () => {
        await Promise.all([gradeSavesSettled(), attendanceSavesSettled()]);
        await downloadFile(button.dataset.exportUrl);
      }).catch(showError),
    );
  });
  const libretaPdf = courseWorkspace.querySelector("#course-export-pdf");
  libretaPdf?.addEventListener("click", () => downloadGradebookPdf(libretaPdf, course.id).catch(showError));
  courseWorkspace.querySelector("#course-profile-form")?.addEventListener("submit", saveCourseEdit);
  courseWorkspace.querySelector("#course-archive-toggle")?.addEventListener("click", () => toggleCourseArchived(course));
  courseWorkspace.querySelector("#course-duplicate-form")?.addEventListener("input", (event) => {
    state.courseDuplicate = { courseId: course.id, ...Object.fromEntries(new FormData(event.currentTarget).entries()) };
  });
  courseWorkspace.querySelector("#course-duplicate-panel")?.addEventListener("toggle", (event) => closeDuplicateForm(event.currentTarget, course));
  courseWorkspace.querySelector("#course-duplicate-form")?.addEventListener("submit", (event) => duplicateCourse(event, course));
  courseWorkspace.querySelector("#course-group-form")?.addEventListener("submit", saveCourseGroup);
  courseWorkspace.querySelector(`[data-fold="course:${CSS.escape(course.id)}:group"]`)?.addEventListener("toggle", (event) => {
    if (!event.currentTarget.open) clearGroupStatus();
  });
  courseWorkspace.querySelector("#course-practice-form")?.addEventListener("submit", saveCoursePractice);
  courseWorkspace.querySelector("#course-import-report")?.addEventListener("click", async (event) => {
    const button = event.target.closest("[data-unenroll]");
    if (!button) return;
    const { studentId, studentName } = button.dataset;
    try {
      if (!(await unenrollStudent(course.id, studentId, studentName))) return;
    } catch (error) {
      button.replaceWith(Object.assign(document.createElement("span"), { className: "submission-meta", textContent: error.message }));
      toastIfAway("courses", error.message);
      return;
    }
    const report = state.importReport?.report;
    if (report) report.missing = report.missing.filter((m) => m.id !== studentId);
    await showEnrollment("Estudiante dado de baja del curso");
  });
  courseWorkspace.querySelector('#course-import-form input[name="file"]')?.addEventListener("change", () => {
    state.importReport = null;
    courseWorkspace.querySelector("#course-import-report").innerHTML = "";
  });
  courseWorkspace.querySelector("#course-import-form")?.addEventListener("submit", (event) => {
    event.preventDefault();
    importMembers(course, event.currentTarget);
  });
  courseWorkspace.querySelector("#course-staff-form")?.addEventListener("submit", (event) => {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    changeCourseStaff(course, "staff", { user_id: data.get("user_id"), manager: data.get("manager") === "on" }, "Docente agregado", event.currentTarget);
  });
  courseWorkspace.querySelectorAll("[data-remove-staff]").forEach((button) => {
    button.addEventListener("click", () => changeCourseStaff(course, "staff/remove", { user_id: button.dataset.userId }, "Docente quitado"));
  });
  courseWorkspace.querySelectorAll("[data-toggle-manager]").forEach((button) => {
    const manager = button.dataset.manager !== "true";
    button.addEventListener("click", () =>
      changeCourseStaff(course, "staff", { user_id: button.dataset.userId, manager }, manager ? "Ahora administra el curso" : "Ya no administra el curso"),
    );
  });
  courseWorkspace.querySelectorAll("[data-disable-practice]").forEach((button) => {
    button.addEventListener("click", () => disableCoursePractice(course, button.dataset.practiceId));
  });
  courseWorkspace.querySelectorAll("[data-practice-week]").forEach((input) => {
    onDateCommit(input, (date) => setPracticeWeek(course, input.dataset.practiceId, date), (message) => showToast(message, "error"));
  });
  courseWorkspace.querySelectorAll("[data-clear-week]").forEach((button) => {
    button.addEventListener("mousedown", (event) => event.preventDefault());
    button.addEventListener("click", () => {
      commitPendingDates(courseWorkspace);
      setPracticeWeek(course, button.dataset.practiceId, null);
    });
  });
  courseWorkspace.querySelectorAll("[data-references-toggle]").forEach((button) => {
    button.addEventListener("click", () => toggleReferences(course, button.dataset.practiceId));
  });
  const openReferences = courseWorkspace.querySelector("[data-references-row]:not([hidden]) [data-references]");
  if (openReferences) loadReferences(course, openReferences);
  courseWorkspace.querySelectorAll("[data-references]").forEach((details) => {
    details.addEventListener("click", (event) => referenceAction(event, course, details));
    details.addEventListener("input", (event) => {
      const row = event.target.closest("[data-ref-row]");
      if (!row) return;
      syncPlaceholders(row);
      keepReferenceDraft(row);
    });
    details.addEventListener("change", (event) => event.target.matches("[data-show-reference]") && setShowReference(course, details, event.target.checked));
  });
  courseWorkspace.querySelectorAll("[data-group-open]").forEach((button) => {
    button.addEventListener("click", () => openGroupWorkspace(button.dataset.groupId));
  });
}

export function renderCourseDirectory(allCourses) {
  if (!courseCatalog) return;
  const archivedCount = allCourses.filter((course) => course.active === false).length;
  const courses = state.showArchivedCourses ? allCourses : allCourses.filter((course) => course.active !== false);
  const archivedToggle = archivedCount
    ? `<label class="checkbox-field"><input type="checkbox" id="course-show-archived" ${state.showArchivedCourses ? "checked" : ""} /> Mostrar archivados (${archivedCount})</label>`
    : "";
  const rows = courses.map(
    (course) => `
      <tr>
        <td class="directory-primary">
          <strong>${escapeHtml(course.name)}</strong>${course.active === false ? ` <span class="chip">Archivado</span>` : ""}
          <div class="submission-meta">${escapeHtml(course.term)}</div>
        </td>
        <td><strong>${course.members.length}</strong></td>
        <td><strong>${course.groups.length}</strong></td>
        <td><strong>${course.practices.length}</strong></td>
        <td class="directory-actions">
          <button type="button" data-course-open data-course-id="${escapeHtml(course.id)}">Editar</button>
        </td>
      </tr>
    `,
  );

  courseCatalog.innerHTML = archivedToggle + (rows.length
    ? `
      <div class="data-table-wrap">
        <table class="data-table">
          <thead>
            <tr>
              <th>Curso</th>
              <th>Estudiantes</th>
              <th>Grupos</th>
              <th>Practicas</th>
              <th>Acciones</th>
            </tr>
          </thead>
          <tbody>${rows.join("")}</tbody>
        </table>
      </div>
    `
    : `<p class="submission-meta">${archivedCount ? "Todos los cursos están archivados." : "No hay cursos creados."}</p>`);

  courseCatalog.querySelector("#course-show-archived")?.addEventListener("change", (event) => {
    state.showArchivedCourses = event.currentTarget.checked;
    renderCourseDirectory(allCourses);
  });
  courseCatalog.querySelectorAll("[data-course-open]").forEach((button) => {
    button.addEventListener("click", () => openCourseWorkspace(button.dataset.courseId));
  });
}

const IMPORT_STATUS = {
  nuevo: "Cuenta nueva",
  inscribir: "Se inscribe",
  ya_inscripto: "Ya inscripto",
  aviso: "Aviso",
  error: "Error",
};

function renderImportReport(report) {
  if (!report) return "";
  const count = (status) => report.rows.filter((row) => row.status === status).length;
  const summary = Object.entries(IMPORT_STATUS)
    .map(([status, label]) => `<span class="chip${count(status) > 0 ? ` ${status}` : ""}">${label}: ${count(status)}</span>`)
    .join(" ");
  const rows = report.rows.map(
    (row) => `
      <tr>
        <td>${row.line}</td>
        <td class="directory-primary"><strong>${escapeHtml(row.name)}</strong> <span class="submission-meta">${escapeHtml(row.document)}</span></td>
        <td>${escapeHtml(row.group)}</td>
        <td><span class="chip ${escapeHtml(row.status)}">${IMPORT_STATUS[row.status] ?? escapeHtml(row.status)}</span> <span class="submission-meta">${escapeHtml(row.message)}</span></td>
      </tr>`,
  );
  const missing = report.missing.length
    ? `<p class="submission-meta">Inscriptos que no están en el archivo (la importación no los quita; si se inscribieron por error, dalos de baja):</p>
       <div class="chips">${report.missing
         .map((m) => `<span class="chip">${escapeHtml(m.display_name)}</span>${report.applied ? `<button type="button" class="btn-danger" data-unenroll data-student-id="${escapeHtml(m.id)}" data-student-name="${escapeHtml(m.display_name)}">Dar de baja</button>` : ""}`)
         .join("")}</div>`
    : "";
  const groups = report.groups_to_create.length
    ? `<p class="submission-meta">${report.applied ? "Grupos creados" : "Grupos a crear"}: ${report.groups_to_create.map(escapeHtml).join(", ")}</p>`
    : "";
  return `
    <p>${report.applied ? "Importación hecha." : "Vista previa: todavía no se cambió nada."} ${summary}</p>
    ${groups}
    ${missing}
    <div class="data-table-wrap">
      <table class="data-table">
        <thead><tr><th>Fila</th><th>Alumno</th><th>Horario</th><th>Estado</th></tr></thead>
        <tbody>${rows.join("")}</tbody>
      </table>
    </div>
    ${report.applied ? "" : `<div class="detail-actions"><button type="button" id="course-import-confirm">Confirmar importación</button></div>`}
  `;
}

async function showEnrollment(message) {
  try {
    await refreshEnrollment(message);
  } catch {
    redrawCourses();
    showToast(RELOAD_FAILED, "error");
  }
}

async function importMembers(course, form, accepted = null) {
  const confirm = accepted !== null;
  const liveBox = () => courseWorkspace.querySelector("#course-import-report");
  let box = liveBox();
  try {
    box.textContent = confirm ? "Importando..." : "Leyendo el archivo...";
    const data = new FormData(form);
    if (confirm) data.append("accepted", JSON.stringify(accepted));
    const report = await postForm(`/api/academic/courses/${course.id}/import?confirm=${confirm}`, data);
    if (confirm) {
      form.reset();
      state.importReport = { courseId: course.id, report };
      await showEnrollment("Inscriptos importados");
      if (!sideData("teach").academic?.courses.some((item) => item.id === course.id)) {
        showToast(importedText(report), "success");
        await afterSaving(refreshSession());
      }
    } else {
      state.importReport = null;
      box = liveBox() ?? box;
      box.innerHTML = renderImportReport(report);
      box.querySelector("#course-import-confirm")?.addEventListener("click", () => {
        const question = importQuestion(report, course.name);
        if (question && !window.confirm(question)) return;
        importMembers(course, form, Object.fromEntries(enrolledTeachers(report).map((teacher) => [teacher.id, teacher.stops_managing])));
      });
    }
  } catch (error) {
    box = liveBox() ?? box;
    box.textContent = error.message;
    revealFold(box, state.folds);
    toastIfAway("courses", error.message);
  }
}

const U_SIG_FIGS_OPTIONS = [
  ["auto", "Automático: 2 si empieza con 1 o 2"],
  ["1", "1 cifra"],
  ["2", "2 cifras"],
];
const NOTATION_OPTIONS = [
  ["auto", "Automática"],
  ["decimal", "Decimal"],
  ["cientifica", "Científica"],
];

function optionsHtml(options, current = "auto") {
  return options
    .map(([value, label]) => `<option value="${value}"${value === current ? " selected" : ""}>${escapeHtml(label)}</option>`)
    .join("");
}

function renderCourseProfileForm(course) {
  return `
    <form id="course-profile-form" class="detail-form detail-form-grid">
      <input name="id" type="hidden" value="${escapeHtml(course.id)}" />
      <label>
        Nombre
        <input name="name" value="${escapeHtml(course.name)}" required />
      </label>
      <label>
        Periodo
        <input name="term" value="${escapeHtml(course.term)}" required />
      </label>
      <label>
        Horas de edición de entregas
        <input name="submission_edit_hours" type="number" min="0" max="72" step="0.5" value="${escapeHtml(String(course.submission_edit_hours ?? 4))}" required />
      </label>
      <label>
        Cifras de U
        <select name="u_sig_figs">${optionsHtml(U_SIG_FIGS_OPTIONS, course.u_sig_figs)}</select>
      </label>
      <label>
        Notación
        <select name="notation">${optionsHtml(NOTATION_OPTIONS, course.notation)}</select>
      </label>
      <label>
        <input name="results_published" type="checkbox" ${course.results_published ? "checked" : ""} />
        Publicar resultado final
      </label>
      <div class="detail-actions">
        <button type="submit">Guardar cambios</button>
        <button type="button" id="course-archive-toggle" class="${course.active === false ? "" : "btn-danger"}">${course.active === false ? "Reactivar curso" : "Archivar curso"}</button>
        <span class="submission-meta">${escapeHtml(state.courseActionStatus)}</span>
      </div>
    </form>
    ${
      canDuplicate(course)
        ? foldHtml(state.folds, `course:${course.id}:duplicate`, {
            className: "add-panel",
            attrs: 'id="course-duplicate-panel"',
            summary: '<span id="course-duplicate">Duplicar curso</span>',
            body: renderCourseDuplicateForm(course),
          })
        : ""
    }
  `;
}

function courseFold(course, id, title, summary, body, className = "") {
  return foldHtml(state.folds, `course:${course.id}:${id}`, {
    className: `panel workspace-panel admin-section${className ? ` ${className}` : ""}`,
    summary: `<h3 class="admin-section-title">${title}${summary ? ` <span class="fold-summary">${summary}</span>` : ""}</h3>`,
    body,
  });
}

function renderCourseDuplicateForm(course) {
  const draft = state.courseDuplicate?.courseId === course.id ? state.courseDuplicate : null;
  return `<form id="course-duplicate-form" class="detail-form detail-form-grid">
      <label>
        Nombre
        <input name="name" value="${escapeHtml(draft?.name ?? `${course.name} (copia)`)}" required />
      </label>
      <label>
        Periodo
        <input name="term" value="${escapeHtml(draft?.term ?? course.term)}" required />
      </label>
      <div class="detail-actions">
        <button type="submit" ${state.courseDuplicatePending === course.id ? "disabled" : ""}>Duplicar</button>
      </div>
    </form>`;
}

function canDuplicate(course) {
  return state.user?.role === "admin" || managedInstitutes().some((institute) => institute.id === course.institute_id);
}

let duplicateError = null;

function closeDuplicateForm(panel, course) {
  if (panel.open) return;
  if (state.courseDuplicatePending === course.id) {
    panel.open = true;
    state.folds[panel.dataset.fold] = true;
    return;
  }
  if (state.courseDuplicate?.courseId === course.id) state.courseDuplicate = null;
  if (duplicateError && state.courseActionStatus === duplicateError) {
    state.courseActionStatus = "";
    const status = courseWorkspace.querySelector("#course-profile-form .detail-actions .submission-meta");
    if (status) status.textContent = "";
  }
  duplicateError = null;
  const form = panel.querySelector("#course-duplicate-form");
  form.elements.name.value = `${course.name} (copia)`;
  form.elements.term.value = course.term;
}

async function duplicateCourse(event, course) {
  event.preventDefault();
  if (state.courseDuplicatePending) {
    state.courseActionStatus = "Ya hay una duplicación en curso";
    redrawCourses();
    return;
  }
  const form = event.currentTarget;
  const input = Object.fromEntries(new FormData(form).entries());
  state.courseDuplicate = { courseId: course.id, ...input };
  state.courseDuplicatePending = course.id;
  form.querySelector('button[type="submit"]').disabled = true;
  state.courseActionStatus = "";
  let copy;
  try {
    copy = await postJson(`/api/academic/courses/${course.id}/duplicate`, input);
  } catch (error) {
    state.courseDuplicatePending = null;
    if (state.activeCourseId === course.id) {
      duplicateError = error.message;
      state.folds[`course:${course.id}:duplicate`] = true;
      courseActionFailed(error.message);
    } else {
      courseListFailed(`No se pudo duplicar "${course.name}": ${error.message}`);
    }
    return;
  }
  clearSent(form);
  state.courseDuplicatePending = null;
  if (state.courseDuplicate?.courseId === course.id) state.courseDuplicate = null;
  delete state.folds[`course:${course.id}:duplicate`];
  const follow = state.activeCourseId === course.id;
  try {
    await refreshAcademic("Curso duplicado");
    if (follow && state.side === "teach" && state.activeCourseId === course.id) {
      openCourseWorkspace(copy.id);
      if (state.activeCourseId === copy.id) {
        state.courseActionStatus = "Curso duplicado";
        renderCoursesPage();
      }
    }
  } catch (error) {
    const message = `Curso duplicado, pero no se pudo actualizar la vista: ${error.message}`;
    if (follow && state.activeCourseId === course.id) state.courseActionStatus = message;
    redrawCourses();
    courseListFailed(message);
  }
}

async function toggleCourseArchived(course) {
  const archive = course.active !== false;
  if (archive && !window.confirm(`¿Archivar "${course.name}"? Queda congelado: nadie entrega ni cambia grupos, inscripciones, prácticas ni instrumentos; las entregas se pueden seguir corrigiendo.`)) return;
  try {
    state.courseActionStatus = "";
    await postJson(`/api/academic/courses/${course.id}`, { name: course.name, term: course.term, active: !archive });
    course.active = !archive;
    state.courseActionStatus = archive ? "Curso archivado" : "Curso reactivado";
    await afterSaving(refreshAcademic(state.courseActionStatus));
  } catch (error) {
    courseActionFailed(error.message);
  }
}

let groupStatus = null;

function clearGroupStatus() {
  groupStatus = null;
  courseWorkspace?.querySelector("[data-group-status]")?.remove();
}

for (const type of ["click", "submit"]) {
  courseWorkspace?.addEventListener(
    type,
    (event) => {
      const action = type === "submit" ? event.target : event.target.closest?.("button");
      if (action && !action.closest('#course-group-form, [data-fold$=":group"]')) clearGroupStatus();
    },
    true,
  );
}

function renderCourseGroupForm(course) {
  return `
    <form id="course-group-form" class="detail-form detail-form-grid">
      <input name="course_id" type="hidden" value="${escapeHtml(course.id)}" />
      <label>
        Nombre
        <input name="name" required placeholder="Grupo 2" />
      </label>
      <label>
        Subgrupos
        <input name="subgroup_count" type="number" min="1" max="24" step="1" value="4" required />
      </label>
      <label>
        Tipo
        <select name="group_type">
          <option value="regular" selected>Regular</option>
          <option value="recuperacion">Recuperacion</option>
        </select>
      </label>
      ${groupScheduleFields()}
      <div class="detail-actions">
        <button type="submit">Crear grupo</button>
        ${groupStatus?.courseId === course.id ? `<span class="submission-meta" data-group-status>${escapeHtml(groupStatus.message)}</span>` : ""}
      </div>
    </form>
  `;
}

function practiceWeekHtml(course, practiceId) {
  const week = course.practice_weeks?.[practiceId] ?? "";
  const locked = course.active === false ? "disabled" : "";
  return `
    <label class="practice-week-field">
      ${week ? `Semana del lunes ${shortDate(week)}` : "Semana"}
      <input type="date" data-practice-week data-practice-id="${escapeHtml(practiceId)}" value="${escapeHtml(week)}" ${locked} />
    </label>
    ${week ? `<button type="button" class="open-only" data-clear-week data-practice-id="${escapeHtml(practiceId)}">Quitar semana</button>` : ""}`;
}

let weekSaving = Promise.resolve();

function setPracticeWeek(course, practiceId, week) {
  weekSaving = weekSaving.then(() => postPracticeWeek(course, practiceId, week));
  return weekSaving;
}

const weekKey = (input) => (input.dataset.practiceWeek === undefined ? null : input.dataset.practiceId);

const PRACTICE_ROW_CONTROLS = ["data-practice-week", "data-clear-week", "data-references-toggle", "data-disable-practice"];

async function postPracticeWeek(course, practiceId, week) {
  const active = document.activeElement;
  const control = PRACTICE_ROW_CONTROLS.find((attr) => active?.hasAttribute?.(attr));
  const focusSelector = control && active.dataset.practiceId ? `[${control}][data-practice-id="${CSS.escape(active.dataset.practiceId)}"]` : null;
  let typed = new Map();
  try {
    await postJson(`/api/academic/courses/${encodeURIComponent(course.id)}/practices/${encodeURIComponent(practiceId)}/week`, { week });
    typed = dirtyDates(courseWorkspace, weekKey);
    await afterSaving(refreshAcademic(week ? "Semana guardada" : "Semana quitada"));
  } catch (error) {
    showError(error);
    typed = dirtyDates(courseWorkspace, weekKey);
    redrawCourses();
  }
  restoreDirtyDates(courseWorkspace, typed, weekKey);
  if (focusSelector) courseWorkspace.querySelector(focusSelector)?.focus();
}

function renderCoursePracticesPanel(course) {
  const enabled = new Set(course.practices.map((practice) => practice.id));
  const available = state.practices.filter(
    (practice) => practice.status === "publicada" && practice.institute_id === course.institute_id && !enabled.has(practice.id),
  );
  const openId = state.folds[`course:${course.id}:references`];
  const rows = course.practices.map((practice) => {
    const open = practice.id === openId;
    const id = escapeHtml(practice.id);
    return `
      <tr>
        <td class="directory-primary">
          <strong>${escapeHtml(practice.name)}</strong>
          ${practice.status === "archivada" ? '<span class="practice-state practice-state--archivada" title="No admite entregas ni la ven los estudiantes; se restaura desde Prácticas">Archivada</span>' : ""}
        </td>
        <td class="practice-week">${practiceWeekHtml(course, practice.id)}</td>
        <td class="directory-actions">
          <button type="button" class="manager-only" data-references-toggle data-practice-id="${id}" aria-expanded="${open}" title="Valores de referencia">Referencias</button>
          <button type="button" class="btn-danger manager-only open-only" data-disable-practice data-practice-id="${id}">Deshabilitar</button>
        </td>
      </tr>
      <tr class="manager-only" data-references-row${open ? "" : " hidden"}>
        <td colspan="3">
          <div data-references data-course-id="${escapeHtml(course.id)}" data-practice-id="${id}">
            <div data-references-body><p class="submission-meta">Cargando…</p></div>
          </div>
        </td>
      </tr>
    `;
  });
  return `
    ${
      rows.length
        ? `<div class="data-table-wrap"><table class="data-table"><tbody>${rows.join("")}</tbody></table></div>`
        : `<p class="submission-meta">No hay practicas habilitadas.</p>`
    }
    <form id="course-practice-form" class="detail-form compact manager-only open-only">
      <input name="course_id" type="hidden" value="${escapeHtml(course.id)}" />
      <label>
        Habilitar practica
        <select name="practice_id" ${available.length ? "" : "disabled"}>
          ${
            available.length
              ? available.map((practice) => `<option value="${escapeHtml(practice.id)}">${escapeHtml(practice.name)}</option>`).join("")
              : `<option value="">Sin practicas disponibles</option>`
          }
        </select>
      </label>
      <div class="detail-actions">
        <button type="submit" ${available.length ? "" : "disabled"}>Habilitar</button>
      </div>
    </form>
  `;
}

function renderCourseStaffPanel(course) {
  const institute = institutes().find((item) => item.id === course.institute_id);
  const isAdmin = Boolean(institute?.can_manage);
  const available = availableCourseTeachers(institute, course);
  const rows = course.staff.map(
    (member) => `
      <tr>
        <td class="directory-primary"><strong>${escapeHtml(member.display_name)}</strong> <span class="submission-meta">${escapeHtml(member.email)}</span></td>
        <td><span class="status-chip">${member.manager ? "Administra el curso" : "Docente"}</span></td>
        <td class="directory-actions">
          ${isAdmin ? `<button type="button" data-toggle-manager data-manager="${member.manager}" data-user-id="${escapeHtml(member.id)}">${member.manager ? "Quitar administración" : "Hacer administrador"}</button>` : ""}
          ${isAdmin || !member.manager ? `<button type="button" class="btn-danger manager-only" data-remove-staff data-user-id="${escapeHtml(member.id)}">Quitar</button>` : ""}
        </td>
      </tr>
    `,
  );
  return `
    ${
      rows.length
        ? `<div class="data-table-wrap"><table class="data-table"><tbody>${rows.join("")}</tbody></table></div>`
        : `<p class="submission-meta">El curso no tiene docentes asignados.</p>`
    }
    ${state.courseStaffStatus ? `<p class="submission-meta">${escapeHtml(state.courseStaffStatus)}</p>` : ""}
    <form id="course-staff-form" class="detail-form compact manager-only">
      <label>
        Agregar docente
        <select name="user_id" ${available.length ? "" : "disabled"}>
          ${
            available.length
              ? available.map((teacher) => `<option value="${escapeHtml(teacher.id)}">${escapeHtml(teacher.display_name)}</option>`).join("")
              : `<option value="">Sin docentes disponibles</option>`
          }
        </select>
      </label>
      ${isAdmin ? `<label class="checkbox-field"><input type="checkbox" name="manager" /> Administra el curso</label>` : ""}
      <div class="detail-actions">
        <button type="submit" ${available.length ? "" : "disabled"}>Agregar</button>
      </div>
    </form>
  `;
}

async function changeCourseStaff(course, action, body, done, form = null) {
  try {
    state.courseStaffStatus = "";
    await postJson(`/api/academic/courses/${course.id}/${action}`, body);
    clearSent(form);
    state.courseStaffStatus = done;
    await afterSaving(refreshAcademic(done));
  } catch (error) {
    state.courseStaffStatus = error.message;
    state.folds[`course:${course.id}:staff`] = true;
    redrawCourses();
    toastIfAway("courses", error.message);
  }
}

function renderCourseGroupsTable(course) {
  if (course.groups.length === 0) return `<p class="submission-meta">No hay grupos creados.</p>`;
  const rows = course.groups.map(
    (group) => `
      <tr>
        <td class="directory-primary"><strong>${escapeHtml(group.name)}</strong>${renderGroupSchedule(group) ? `<div class="submission-meta">${escapeHtml(renderGroupSchedule(group))}</div>` : ""}</td>
        <td><strong>${group.members.length}</strong></td>
        <td>
          <strong>${group.subgroup_count ?? 4}</strong>
          <div class="submission-meta">${group.group_type === "recuperacion" ? "Recuperación" : "Regular"}</div>
        </td>
        <td>${groupMembersHtml(group, "course")}</td>
        <td class="directory-actions">
          <button type="button" data-group-open data-group-id="${escapeHtml(group.id)}">Editar</button>
        </td>
      </tr>
    `,
  );
  return `
    <div class="data-table-wrap">
      <table class="data-table">
        <thead>
          <tr>
            <th>Grupo</th>
            <th>Estudiantes</th>
            <th>Subgrupos</th>
            <th>Integrantes</th>
            <th>Acciones</th>
          </tr>
        </thead>
        <tbody>${rows.join("")}</tbody>
      </table>
    </div>
  `;
}

export function openCourseWorkspace(courseId) {
  if (!canLeaveBoard(null)) return;
  groupStatus = null;
  state.activeCourseId = courseId;
  state.courseActionStatus = "";
  if (state.courseDuplicate?.courseId !== courseId) state.courseDuplicate = null;
  state.courseStaffStatus = "";
  referenceDrafts.clear();
  courseWorkspace.innerHTML = "";
  renderCoursesPage();
  selectView("courses");
}

export function closeCourseWorkspace() {
  groupStatus = null;
  state.activeCourseId = null;
  state.courseActionStatus = "";
  state.courseStaffStatus = "";
  referenceDrafts.clear();
  renderCoursesPage();
}

async function saveCourseEdit(event) {
  event.preventDefault();
  const form = event.currentTarget;
  const payload = Object.fromEntries(new FormData(form).entries());
  const status = form.querySelector(".detail-actions .submission-meta");
  const published = form.elements.results_published;
  try {
    state.courseActionStatus = "";
    await postJson(`/api/academic/courses/${payload.id}`, {
      name: payload.name,
      term: payload.term,
      submission_edit_hours:
        payload.submission_edit_hours === "" ? null : Number(payload.submission_edit_hours),
      u_sig_figs: payload.u_sig_figs,
      notation: payload.notation,
      results_published: changedCheckbox(published),
    });
  } catch (error) {
    state.courseActionStatus = error.message;
    status.textContent = error.message;
    toastIfAway("courses", error.message);
    return;
  }
  markSaved(form, payload);
  if (published) published.defaultChecked = "results_published" in payload;
  const saved = sideData("teach").academic?.courses.find((item) => item.id === payload.id);
  if (saved && published) saved.results_published = published.defaultChecked;
  state.courseActionStatus = "Cambios guardados";
  status.textContent = state.courseActionStatus;
  try {
    await refreshAcademic("Curso actualizado");
  } catch (error) {
    courseListFailed(`Cambios guardados, pero no se pudo actualizar la vista: ${error.message}`);
  }
}

async function saveCourseGroup(event) {
  event.preventDefault();
  clearGroupStatus();
  const form = event.currentTarget;
  const payload = Object.fromEntries(new FormData(form).entries());
  try {
    state.courseActionStatus = "";
    const query = tableQuery(state.tables, "groups");
    const created = await postJson(`/api/academic/courses/${payload.course_id}/groups`, {
      name: payload.name,
      subgroup_count: Number(payload.subgroup_count),
      group_type: payload.group_type,
      ...groupSchedulePayload(payload),
    });
    clearSent(form);
    groupStatus = { courseId: payload.course_id, message: "Grupo creado" };
    try {
      await refreshAcademic("Grupo creado");
    } catch (error) {
      groupStatus = { courseId: payload.course_id, message: `Grupo creado, pero no se pudo actualizar la lista: ${error.message}` };
      redrawCourses();
      courseListFailed(groupStatus.message);
      return;
    }
    resetTableSearch(state.tables, "groups", created.id, query);
    renderGroupDirectory();
  } catch (error) {
    groupStatus = { courseId: payload.course_id, message: error.message };
    state.folds[`course:${payload.course_id}:group`] = true;
    redrawCourses();
    toastIfAway("courses", error.message);
    const form = courseWorkspace.querySelector("#course-group-form");
    if (form?.elements.course_id.value === payload.course_id && !unsavedFields(form).length) restoreSnapshot(form, Object.entries(payload));
  }
}

async function saveCoursePractice(event) {
  event.preventDefault();
  const form = event.currentTarget;
  const payload = Object.fromEntries(new FormData(form).entries());
  try {
    state.courseActionStatus = "";
    await postJson(`/api/academic/courses/${payload.course_id}/practices`, { practice_id: payload.practice_id });
    clearSent(form);
    state.courseActionStatus = "Practica habilitada";
    await afterSaving(refreshAcademic("Practica habilitada"));
  } catch (error) {
    courseActionFailed(error.message);
  }
}

async function disableCoursePractice(course, practiceId) {
  const practice = course.practices.find((item) => item.id === practiceId);
  if (!window.confirm(`¿Deshabilitar "${practice?.name ?? practiceId}" en este curso? Los estudiantes ya no podran entregarla; las entregas hechas se conservan.`)) return;
  try {
    state.courseActionStatus = "";
    await postJson(`/api/academic/courses/${course.id}/practices/remove`, { practice_id: practiceId });
    state.courseActionStatus = "Practica deshabilitada";
    await afterSaving(refreshAcademic("Practica deshabilitada"));
  } catch (error) {
    courseActionFailed(error.message);
  }
}

const rowKey = (row) => {
  const { courseId, practiceId } = row.closest("[data-references]").dataset;
  return `${courseId}|${practiceId}|${row.closest("[data-result-id]").dataset.resultId}|${row.dataset.groupId}|${row.dataset.subgroup}`;
};

const busyRows = new Set();
const referenceDrafts = new Map();
const busyShow = new Set();

function syncPlaceholders(row) {
  const locked = busyRows.has(rowKey(row)) || Boolean(row.closest("[data-archived]"));
  row.querySelectorAll("input, button").forEach((control) => (control.disabled = locked));
  if (!row.querySelector("input")) return;
  const u = row.querySelector('[name="u_expanded"]');
  const k = row.querySelector('[name="k"]');
  if (u.value.trim() === "" && k.value !== "") [k.dataset.kept, k.value] = [k.value, ""];
  else if (u.value.trim() !== "" && k.value === "" && k.dataset.kept) [k.value, k.dataset.kept] = [k.dataset.kept, ""];
  k.disabled ||= u.value.trim() === "";
  const inherit = row.dataset.inheritValue && row.dataset.own !== "true" && [...row.querySelectorAll("input")].every((input) => input.value.trim() === "");
  row.querySelector('[name="value"]').placeholder = inherit ? row.dataset.inheritValue : "";
  u.placeholder = inherit ? row.dataset.inheritU : "exacta";
  k.placeholder = inherit ? row.dataset.inheritK : "2";
}

function toggleReferences(course, practiceId) {
  const key = `course:${course.id}:references`;
  state.folds[key] = state.folds[key] === practiceId ? undefined : practiceId;
  courseWorkspace.querySelectorAll("[data-references-toggle]").forEach((button) => {
    const open = button.dataset.practiceId === state.folds[key];
    button.setAttribute("aria-expanded", String(open));
    const row = button.closest("tr").nextElementSibling;
    row.hidden = !open;
    const details = row.querySelector("[data-references]");
    if (open && !details.dataset.loaded) loadReferences(course, details);
  });
}

function keepReferenceDraft(row) {
  const inputs = [...row.querySelectorAll("input")];
  const kept = row.querySelector('[name="k"]')?.dataset.kept ?? "";
  if (kept || inputs.some((input) => input.value !== input.defaultValue)) {
    referenceDrafts.set(rowKey(row), { values: inputs.map((input) => [input.name, input.value]), kept });
  } else referenceDrafts.delete(rowKey(row));
}

function liveReferences(course, details) {
  const selector = `[data-references][data-course-id="${CSS.escape(course.id)}"][data-practice-id="${CSS.escape(details.dataset.practiceId)}"]`;
  return courseWorkspace.querySelector(selector) ?? details;
}

const referenceRequests = new Map();
const referenceCache = new Map();

async function loadReferences(course, details) {
  const body = details.querySelector("[data-references-body]");
  const practiceId = details.dataset.practiceId;
  const showKey = `${course.id}|${practiceId}`;
  const request = (referenceRequests.get(showKey) ?? 0) + 1;
  referenceRequests.set(showKey, request);
  const base = `/api/academic/courses/${encodeURIComponent(course.id)}/practices/${encodeURIComponent(practiceId)}`;
  const definitionUrl = `/api/practices/${encodeURIComponent(practiceId)}/definition`;
  const cached = referenceCache.get(showKey);
  if (cached && !body.querySelector("[data-ref-row]")) paintReferences(course, details, cached.data, cached.definition);
  let data, definition;
  try {
    let draft, published;
    [data, draft, published] = await Promise.all([
      fetchJson(`${base}/references`),
      fetchJson(definitionUrl),
      fetchJson(`${definitionUrl}?published=true`),
    ]);
    definition = mergeDefinitions(draft, published);
  } catch (error) {
    if (request !== referenceRequests.get(showKey)) return;
    if (body.querySelector("[data-ref-row]")) {
      body.querySelector("[data-references-stale]")?.remove();
      body.insertAdjacentHTML("afterbegin", `<p class="submission-meta" data-references-stale role="status">No se pudieron actualizar los valores: los que ves pueden estar desactualizados (${escapeHtml(error.message)}).</p>`);
    } else body.innerHTML = `<p class="submission-meta">${escapeHtml(error.message)}</p>`;
    return;
  }
  if (request !== referenceRequests.get(showKey)) return;
  body.querySelector("[data-references-stale]")?.remove();
  const unchanged = details.dataset.loaded && cached && JSON.stringify(cached) === JSON.stringify({ data, definition });
  referenceCache.set(showKey, { data, definition });
  if (!unchanged) paintReferences(course, details, data, definition);
}

function paintReferences(course, details, data, definition) {
  const body = details.querySelector("[data-references-body]");
  const showKey = `${course.id}|${details.dataset.practiceId}`;
  const shown = busyShow.has(showKey) ? body.querySelector("[data-show-reference]")?.checked : null;
  const active = body.contains(document.activeElement) && document.activeElement.closest("[data-ref-row]") ? document.activeElement : null;
  const focusKey = active && rowKey(active.closest("[data-ref-row]"));
  body.innerHTML = referencesMarkup(course, data, definition);
  details.dataset.loaded = "true";
  const toggle = body.querySelector("[data-show-reference]");
  if (shown != null) toggle.checked = shown;
  if (busyShow.has(showKey)) toggle.disabled = true;
  body.querySelectorAll("[data-ref-row]").forEach((row) => {
    const draft = row.querySelector("input") && !row.closest("[data-archived]") ? referenceDrafts.get(rowKey(row)) : null;
    for (const [name, value] of draft?.values ?? []) {
      const input = row.querySelector(`[name="${name}"]`);
      if (input) input.value = value;
    }
    const k = row.querySelector('[name="k"]');
    if (draft?.kept && k) k.dataset.kept = draft.kept;
    syncPlaceholders(row);
  });
  const again = focusKey && [...body.querySelectorAll("[data-ref-row]")].find((row) => rowKey(row) === focusKey)?.querySelector(`[name="${active.name}"]`);
  if (again && !again.disabled) {
    again.focus();
    try {
      again.setSelectionRange(active.selectionStart, active.selectionEnd);
    } catch {}
  }
}

function referencesMarkup(course, data, definition) {
  const results = (definition.results ?? []).map((r) => ({ id: r.id, symbol: r.symbol, name: r.name, unit: r.unit }));
  for (const ref of data.references) {
    if (!results.some((r) => r.id === ref.result_id)) {
      results.push({ id: ref.result_id, symbol: ref.result_symbol, name: ref.result_name, unit: ref.result_unit, orphan: ref.orphan });
    }
  }
  const levels = [
    { label: "Curso", group: null, number: null },
    ...course.groups.flatMap((g) => [
      { label: escapeHtml(g.name), group: g.id, number: null },
      ...Array.from({ length: g.subgroup_count ?? 4 }, (_, i) => ({
        label: `${escapeHtml(g.name)} · ${subgroupLabel(i + 1, g.subgroup_names?.[i + 1])}`,
        group: g.id,
        number: i + 1,
      })),
    ]),
  ];
  const own = (id, level) =>
    data.references.find((r) => r.result_id === id && (r.group_id ?? null) === level.group && (r.subgroup_number ?? null) === level.number);
  const attr = (v) => (v == null ? "" : escapeHtml(String(v)));
  const table = (result) => `
    <h4>${formatSymbolHtml(definition.display_symbols?.[result.symbol] ?? result.symbol)} <span class="submission-meta">${escapeHtml(result.name)}${result.unit ? ` · ${unitHtml(result.unit)}` : ""}${result.orphan ? " · el resultado ya no existe" : ""}</span></h4>
    <div class="data-table-wrap">
      <table class="data-table reference-table" data-result-id="${attr(result.id)}">
        <thead><tr><th>Nivel</th><th>Valor</th><th>U</th><th>k</th><th></th></tr></thead>
        <tbody>
          ${levels
            .map((level) => {
              const ref = own(result.id, level);
              if (result.orphan) {
                return ref
                  ? `
            <tr data-ref-row data-group-id="${attr(level.group)}" data-subgroup="${attr(level.number)}">
              <td class="directory-primary">${level.label}</td>
              <td>${attr(ref.value)}</td><td>${ref.u_expanded == null ? "exacta" : attr(ref.u_expanded)}</td><td>${ref.u_expanded == null ? "" : attr(ref.k)}</td>
              <td class="directory-actions"><button type="button" class="btn-danger open-only" data-ref-delete data-ref-id="${attr(ref.id)}">Borrar</button></td>
            </tr>`
                  : "";
              }
              const up = inheritedReference(data.references, result.id, level.group, level.number);
              return `
            <tr data-ref-row data-group-id="${attr(level.group)}" data-subgroup="${attr(level.number)}" data-own="${Boolean(ref)}"
              data-inherit-value="${attr(up?.value)}" data-inherit-u="${attr(up?.u_expanded ?? "exacta")}" data-inherit-k="${attr(up?.u_expanded == null ? null : up.k)}">
              <td class="directory-primary">${level.label}</td>
              <td><input name="value" type="number" step="any" value="${attr(ref?.value)}" /></td>
              <td><input name="u_expanded" type="number" min="0" step="any" value="${attr(ref?.u_expanded)}" /></td>
              <td><input name="k" type="number" min="1" max="4" step="any" value="${attr(ref?.u_expanded == null ? null : ref.k)}" /></td>
              <td class="directory-actions">
                <button type="button" class="open-only" data-ref-save>Guardar</button>
                ${ref ? `<button type="button" class="btn-danger open-only" data-ref-delete data-ref-id="${attr(ref.id)}">Borrar</button>` : ""}
              </td>
            </tr>`;
            })
            .join("")}
        </tbody>
      </table>
    </div>`;
  return `
    <label class="checkbox-field"><input type="checkbox" data-show-reference ${data.show_reference ? "checked" : ""} ${course.active === false ? "disabled" : ""} /> Mostrar al alumno (cuando se habiliten los resultados)</label>
    <p class="submission-meta">Vacío hereda del nivel de arriba (en gris). U vacía: referencia exacta.</p>
    ${results.length ? results.map(table).join("") : `<p class="submission-meta">La práctica no tiene resultados.</p>`}`;
}

async function referenceAction(event, course, details) {
  const button = event.target.closest("[data-ref-save], [data-ref-delete]");
  if (!button) return;
  const base = `/api/academic/courses/${encodeURIComponent(course.id)}/practices/${encodeURIComponent(details.dataset.practiceId)}/references`;
  const row = button.closest("[data-ref-row]");
  const key = rowKey(row);
  busyRows.add(key);
  syncPlaceholders(row);
  try {
    if (button.matches("[data-ref-delete]")) {
      await deleteJson(`${base}/${encodeURIComponent(button.dataset.refId)}`);
      showToast("Valor de referencia borrado", "success");
    } else {
      const field = (name, label) => referenceNumber(row.querySelector(`[name="${name}"]`), label);
      const value = field("value", "Valor");
      if (value === null) throw new Error("Ingresá el valor de referencia");
      const u_expanded = field("u_expanded", "U");
      const k = field("k", "k");
      await postJson(base, {
        result_id: row.closest("[data-result-id]").dataset.resultId,
        group_id: row.dataset.groupId || null,
        subgroup_number: row.dataset.subgroup ? Number(row.dataset.subgroup) : null,
        value,
        u_expanded,
        k,
      });
      showToast("Valor de referencia guardado", "success");
    }
    referenceDrafts.delete(key);
    busyRows.delete(key);
    referenceCache.delete(`${course.id}|${details.dataset.practiceId}`);
    await loadReferences(course, liveReferences(course, details));
  } catch (error) {
    showError(error);
  } finally {
    busyRows.delete(key);
    const current = [...liveReferences(course, details).querySelectorAll("[data-ref-row]")].find((r) => rowKey(r) === key);
    if (current) syncPlaceholders(current);
  }
}

async function setShowReference(course, details, show) {
  const key = `${course.id}|${details.dataset.practiceId}`;
  const toggle = () => liveReferences(course, details).querySelector("[data-show-reference]") ?? document.createElement("input");
  busyShow.add(key);
  toggle().disabled = true;
  try {
    await postJson(`/api/academic/courses/${encodeURIComponent(course.id)}/practices/${encodeURIComponent(details.dataset.practiceId)}/show-reference`, { show });
    toggle().checked = show;
    if (referenceCache.has(key)) referenceCache.get(key).data.show_reference = show;
    showToast(show ? "El alumno verá la referencia cuando se habiliten sus resultados" : "El alumno ya no ve la referencia", "success");
  } catch (error) {
    showError(error);
    toggle().checked = !show;
  } finally {
    busyShow.delete(key);
    toggle().disabled = course.active === false;
  }
}
