import { state } from "./state.js";
import { groupDirectory, groupWorkspace } from "./dom.js";
import { fetchJson, postJson } from "./api.js";
import { showError, showToast } from "./toast.js";
import { escapeHtml, allGroups, foldHtml, openCourses, studentCourses, studentGroups, studentTotals, renderGroupType, renderGroupSchedule, groupScheduleFields, groupSchedulePayload, subgroupLabel, matchingMembers, mountTable, tableQuery, wireFolds, longDate, onDateCommit, commitPendingDates, dirtyDates, restoreDirtyDates } from "./lib.js";
import { refreshAcademic } from "./academic.js";
import { canLeaveBoard, renderGroupBoard, wireGroupBoard } from "./group-board.js";
import { selectView } from "./navigation.js";
import { openStudentWorkspace, renderStudentPoints } from "./students.js";

const groupOwnFields = (g) => [g.name, g.courseName, g.courseActive ? "" : "Archivado", g.courseTerm, g.members.length, g.subgroup_count ?? 4, renderGroupType(g.group_type), renderGroupSchedule(g), g.start_time ?? "", g.end_time ?? ""];

export function groupMembersHtml(group, screen, query = "") {
  const n = group.members.length;
  if (!n) return `<span class="submission-meta">Sin estudiantes</span>`;
  const matches = matchingMembers(group.members, groupOwnFields(group), query, (m) => m.display_name);
  const fold = foldHtml(state.folds, `${screen}:group:${group.id}:members`, {
    className: "members-fold",
    summary: `${n} ${n === 1 ? "integrante" : "integrantes"}`,
    body: `<div class="directory-listing">${group.members.map((member) => `<span class="inline-pill">${escapeHtml(member.display_name)}</span>`).join("")}</div>`,
  });
  return matches.length ? `${fold}<div class="submission-meta">coincide: ${matches.map((m) => escapeHtml(m.display_name)).join(", ")}</div>` : fold;
}

export function renderGroupDirectory() {
  if (!groupDirectory || !state.academic) return;
  wireFolds(groupDirectory, state.folds);
  const archivedCount = state.academic.courses.filter((course) => course.active === false && course.groups.length).length;
  const groups = allGroups(state.showArchivedCourses ? state.academic : { courses: openCourses(state.academic) });
  const archivedToggle = archivedCount
    ? `<label class="checkbox-field"><input type="checkbox" id="group-show-archived" ${state.showArchivedCourses ? "checked" : ""} /> Mostrar archivados (${archivedCount})</label>`
    : "";

  const row = (group) => `
      <tr>
        <td class="directory-primary">
          <strong>${escapeHtml(group.name)}</strong>
          ${renderGroupSchedule(group) ? `<div class="submission-meta">${escapeHtml(renderGroupSchedule(group))}</div>` : ""}
        </td>
        <td>
          <strong>${escapeHtml(group.courseName)}</strong>${group.courseActive ? "" : ` <span class="chip">Archivado</span>`}
          <div class="submission-meta">${escapeHtml(group.courseTerm)}</div>
        </td>
        <td>
          <strong>${group.members.length}</strong>
          <div class="submission-meta">estudiantes</div>
        </td>
        <td>
          <strong>${group.subgroup_count ?? 4}</strong>
          <div class="submission-meta">${renderGroupType(group.group_type)}</div>
        </td>
        <td>${groupMembersHtml(group, "groups", tableQuery(state.tables, "groups"))}</td>
        <td class="directory-actions">
          <button type="button" data-group-open data-group-id="${escapeHtml(group.id)}">Editar</button>
        </td>
      </tr>`;

  groupDirectory.innerHTML = `${archivedToggle}<div data-table-box></div>`;
  groupDirectory.querySelector("#group-show-archived")?.addEventListener("change", (event) => {
    state.showArchivedCourses = event.currentTarget.checked;
    renderGroupDirectory();
  });

  mountTable(groupDirectory.querySelector("[data-table-box]"), state.tables, "groups", groups, {
    columns: [
      { label: "Grupo", sort: (g) => g.name },
      { label: "Curso", sort: (g) => g.courseName },
      { label: "Cantidad", sort: (g) => g.members.length },
      { label: "Subgrupos", sort: (g) => g.subgroup_count ?? 4 },
      { label: "Estudiantes" },
      { label: "Acciones" },
    ],
    fields: (g) => [...groupOwnFields(g), ...g.members.map((m) => m.display_name)],
    row,
    noun: ["grupo", "grupos"],
    empty: archivedCount ? "Todos los grupos son de cursos archivados." : "No hay grupos creados.",
    wire: (box) => {
      box.querySelectorAll("[data-group-open]").forEach((button) => {
        button.addEventListener("click", () => openGroupWorkspace(button.dataset.groupId));
      });
    },
  });
}

export function renderGroupsPage() {
  renderGroupDirectory();
  if (!groupWorkspace) return;

  const group = allGroups(state.academic).find((item) => item.id === state.activeGroupId);
  if (!group) {
    groupWorkspace.innerHTML = "";
    groupWorkspace.classList.add("hidden");
    groupDirectory.closest(".panel")?.classList.remove("hidden");
    return;
  }

  groupWorkspace.toggleAttribute("data-can-manage", Boolean(group.courseCanManage));
  groupWorkspace.toggleAttribute("data-archived", !group.courseActive);
  groupWorkspace.innerHTML = `
    <div class="workspace-head">
      <div>
        <button type="button" class="back-link" id="group-workspace-back">Volver al listado</button>
        <h3>${escapeHtml(group.name)}</h3>
        <p class="submission-meta">${escapeHtml(group.courseName)} (${escapeHtml(group.courseTerm)})${renderGroupSchedule(group) ? ` · ${escapeHtml(renderGroupSchedule(group))}` : ""}</p>
        ${group.courseActive ? "" : `<p class="submission-meta">Curso archivado: el grupo no se puede modificar.</p>`}
      </div>
      <div class="metrics compact-metrics">
        <div class="metric">
          <div class="metric-label">Estudiantes</div>
          <div class="metric-value" data-group-member-count>${group.members.length}</div>
        </div>
        <div class="metric">
          <div class="metric-label">Subgrupos</div>
          <div class="metric-value">${group.subgroup_count ?? 4}</div>
        </div>
        <div class="metric">
          <div class="metric-label">Tipo</div>
          <div class="metric-value metric-text">${renderGroupType(group.group_type)}</div>
        </div>
      </div>
    </div>

    <section class="panel workspace-panel group-profile-panel manager-only open-only">
      <h3>Datos del grupo</h3>
      ${renderGroupProfileForm(group)}
    </section>

    <section class="panel workspace-panel" id="group-dates">
      ${foldHtml(state.folds, `group:${group.id}:dates`, {
        summary: "Fechas de las prácticas",
        body: `<div data-group-dates><p class="submission-meta">Cargando…</p></div>`,
      })}
    </section>

    <section class="panel workspace-panel">
      <h3>Subgrupos del grupo</h3>
      ${renderGroupSubgroupsPanel(group)}
    </section>

    <section class="panel workspace-panel" id="group-board">
      ${renderGroupBoard(group)}
    </section>

    <section class="panel workspace-panel" id="group-members">
      <h3>Estudiantes del grupo</h3>
      ${renderGroupMembersPanel(group)}
    </section>
  `;

  groupWorkspace.classList.remove("hidden");
  groupDirectory.closest(".panel")?.classList.add("hidden");
  groupWorkspace.querySelector("#group-workspace-back")?.addEventListener("click", closeGroupWorkspace);
  groupWorkspace.querySelector("#group-profile-form")?.addEventListener("submit", saveGroupEdit);
  groupWorkspace.querySelector("#group-subgroup-names-form")?.addEventListener("submit", saveSubgroupNames);
  wireGroupBoard(groupWorkspace.querySelector("#group-board"), group, renderBoard, renderMembers);
  wireGroupMembers(groupWorkspace.querySelector("#group-members"));
  wireFolds(groupWorkspace, state.folds);
  const datesFold = groupWorkspace.querySelector("#group-dates details");
  let datesLoaded = false;
  const loadDatesOnce = () => {
    if (!datesFold.open || datesLoaded) return;
    datesLoaded = true;
    loadGroupDates(group);
  };
  datesFold?.addEventListener("toggle", loadDatesOnce);
  if (datesFold) loadDatesOnce();
}

async function loadGroupDates(group) {
  const container = () => (state.activeGroupId === group.id ? groupWorkspace?.querySelector("[data-group-dates]") : null);
  let dates;
  try {
    dates = await fetchJson(`/api/academic/groups/${encodeURIComponent(group.id)}/practice-dates`);
  } catch (error) {
    if (container()) container().innerHTML = `<p class="submission-meta">${escapeHtml(error.message)}</p>`;
    return;
  }
  const box = container();
  if (!box) return;
  const active = box.contains(document.activeElement) ? document.activeElement : null;
  const focusPractice = active?.closest("tr")?.dataset.practiceId;
  const focusTarget = active?.dataset.dateField ? `[data-date-field="${active.dataset.dateField}"]` : "[data-reset-dates]";
  const typed = dirtyDates(box, dateKey);
  box.innerHTML = groupDatesHtml(dates, group);
  restoreDirtyDates(box, typed, dateKey);
  if (focusPractice) box.querySelector(`tr[data-practice-id="${CSS.escape(focusPractice)}"] ${focusTarget}`)?.focus();
  box.querySelectorAll("[data-date-field]").forEach((input) => {
    onDateCommit(
      input,
      (date) => saveGroupDates(group, input.closest("tr").dataset.practiceId, { [input.dataset.dateField]: date }),
      (message) => showToast(message, "error"),
    );
  });
  box.querySelectorAll("[data-reset-dates]").forEach((button) => {
    button.addEventListener("mousedown", (event) => event.preventDefault());
    button.addEventListener("click", () => {
      commitPendingDates(box);
      saveGroupDates(group, button.closest("tr").dataset.practiceId, { session_date: null, due_date: null });
    });
  });
}

const dateKey = (input) => `${input.closest("tr")?.dataset.practiceId}:${input.dataset.dateField}`;

function groupDatesHtml(dates, group) {
  if (!dates.length) return `<p class="submission-meta">No hay prácticas en el curso.</p>`;
  const locked = group.courseActive ? "" : "disabled";
  const changed = `<span class="chip">cambiada</span>`;
  const cell = (row, field, overridden) => `
    <td>
      <div class="date-cell">
      <input type="date" data-date-field="${field}" value="${escapeHtml(row[field] ?? "")}" ${locked} aria-label="${field === "session_date" ? "Clase" : "Entrega hasta"} de ${escapeHtml(row.title)}" />
      ${row[field] ? `<span class="submission-meta">${escapeHtml(longDate(row[field]))}</span>` : ""}
      ${overridden ? changed : ""}
      </div>
    </td>`;
  const rows = dates.map(
    (row) => `
      <tr data-practice-id="${escapeHtml(row.practice_id)}">
        <td class="directory-primary"><strong>${escapeHtml(row.title)}</strong>${row.enabled ? "" : ` <span class="chip">deshabilitada</span>`}</td>
        ${cell(row, "session_date", row.session_overridden)}
        ${cell(row, "due_date", row.due_overridden)}
        <td class="directory-actions">${row.session_overridden || row.due_overridden ? `<button type="button" class="open-only" data-reset-dates>Restablecer</button>` : ""}</td>
      </tr>`,
  );
  return `
    <div class="data-table-wrap">
      <table class="data-table group-dates-table">
        <thead><tr><th>Práctica</th><th>Clase</th><th>Entrega hasta</th><th></th></tr></thead>
        <tbody>${rows.join("")}</tbody>
      </table>
    </div>
    <p class="submission-meta">Sin cambios, la clase sale de la semana de la práctica y el día del grupo, y la entrega vence 7 días después.</p>`;
}

let datesSaving = Promise.resolve();

function saveGroupDates(group, practiceId, change) {
  datesSaving = datesSaving.then(() => postGroupDates(group, practiceId, change));
  return datesSaving;
}

async function postGroupDates(group, practiceId, change) {
  try {
    await postJson(`/api/academic/groups/${encodeURIComponent(group.id)}/practices/${encodeURIComponent(practiceId)}/dates`, change);
    showToast("Fechas guardadas", "success");
  } catch (error) {
    showError(error);
  }
  await loadGroupDates(group);
}

function wireGroupMembers(container) {
  container.querySelectorAll("[data-student-open]").forEach((button) => {
    button.addEventListener("click", () => openStudentWorkspace(button.dataset.studentId, button.dataset.studentOpen));
  });
  container.querySelectorAll("[data-remove-group-member]").forEach((button) => {
    button.addEventListener("click", () => removeGroupMember(button.dataset.groupId, button.dataset.studentId, "group"));
  });
}

function renderMembers() {
  const group = allGroups(state.academic).find((item) => item.id === state.activeGroupId);
  const container = groupWorkspace?.querySelector("#group-members");
  if (!group || !container) return renderGroupsPage();
  renderGroupDirectory();
  groupWorkspace.querySelector("[data-group-member-count]").textContent = group.members.length;
  container.innerHTML = `<h3>Estudiantes del grupo</h3>${renderGroupMembersPanel(group)}`;
  wireGroupMembers(container);
  renderBoard();
}

function renderGroupProfileForm(group) {
  return `
    <form id="group-profile-form" class="detail-form detail-form-grid">
      <input name="id" type="hidden" value="${escapeHtml(group.id)}" />
      <label>
        Nombre
        <input name="name" value="${escapeHtml(group.name)}" required />
      </label>
      <label>
        Subgrupos
        <input name="subgroup_count" type="number" min="1" max="24" step="1" value="${escapeHtml(group.subgroup_count ?? 4)}" required />
      </label>
      <label>
        Tipo
        <select name="group_type">
          <option value="regular" ${group.group_type === "recuperacion" ? "" : "selected"}>Regular</option>
          <option value="recuperacion" ${group.group_type === "recuperacion" ? "selected" : ""}>Recuperacion</option>
        </select>
      </label>
      ${groupScheduleFields(group)}
      <div class="detail-actions">
        <button type="submit">Guardar cambios</button>
        <span class="submission-meta">${escapeHtml(state.groupActionStatus)}</span>
      </div>
    </form>
  `;
}

function renderGroupSubgroupsPanel(group) {
  const names = group.subgroup_names ?? {};
  const subgroups = Array.from({ length: group.subgroup_count ?? 4 }, (_, index) => index + 1);
  return `
    <form id="group-subgroup-names-form" class="detail-form detail-form-grid open-only" data-group-id="${escapeHtml(group.id)}">
      ${subgroups
        .map(
          (n) => `
            <label>
              ${subgroupLabel(n, null)}
              <input name="${n}" maxlength="40" placeholder="Sin nombre" value="${escapeHtml(names[n] ?? "")}" data-original="${escapeHtml(names[n] ?? "")}" />
            </label>`,
        )
        .join("")}
      <div class="detail-actions">
        <button type="submit">Guardar nombres</button>
        <span class="submission-meta">${escapeHtml(state.subgroupNameStatus)}</span>
      </div>
    </form>
  `;
}

async function saveSubgroupNames(event) {
  event.preventDefault();
  const form = event.currentTarget;
  const groupId = form.dataset.groupId;
  const pending = new Map(
    [...form.querySelectorAll("input")]
      .filter((input) => input.value.trim() !== input.dataset.original)
      .map((input) => [input.name, input.value]),
  );
  const changedCount = pending.size;
  const saved = new Map();
  form.querySelector('button[type="submit"]').disabled = true;
  try {
    state.subgroupNameStatus = "";
    state.groupActionStatus = "";
    for (const [number, name] of [...pending]) {
      await postJson(`/api/academic/groups/${encodeURIComponent(groupId)}/subgroups/${number}/name`, { name });
      saved.set(number, name.trim());
      pending.delete(number);
    }
  } catch (error) {
    rememberSubgroupNames(groupId, saved);
    state.subgroupNameStatus = error.message;
    renderGroupsPage();
    const fresh = document.querySelector("#group-subgroup-names-form");
    for (const [number, name] of pending) {
      const input = fresh?.querySelector(`input[name="${number}"]`);
      if (input) input.value = name;
    }
    return;
  }
  rememberSubgroupNames(groupId, saved);
  state.subgroupNameStatus = changedCount ? "Nombres guardados" : "Sin cambios";
  renderGroupsPage();
  if (!changedCount) return;
  try {
    const { refreshSubmissionLabels } = await import("./submissions.js");
    await refreshSubmissionLabels();
  } catch {
    showToast("Se guardaron los nombres, pero no se pudo actualizar la lista de entregas. Recargá la página.", "error");
  }
}

function rememberSubgroupNames(groupId, saved) {
  for (const course of state.academic?.courses ?? []) {
    const group = course.groups.find((g) => g.id === groupId);
    if (!group) continue;
    group.subgroup_names ??= {};
    for (const [number, name] of saved) {
      if (name) group.subgroup_names[number] = name;
      else delete group.subgroup_names[number];
    }
  }
}

function renderGroupMembersPanel(group) {
  if (group.members.length === 0) {
    return `<p class="submission-meta">Sin estudiantes asignados.</p>`;
  }

  const rows = group.members.map((student) => {
    const courses = studentCourses(state.academic, student.id);
    const groups = studentGroups(state.academic, student.id);
    const totals = studentTotals(state.gradebooks, student.id);
    return `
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
          <div class="submission-meta">${groups.map((item) => `${escapeHtml(item.courseName)} / ${escapeHtml(item.name)}`).join(", ") || "Sin grupos"}</div>
        </td>
        <td>${renderStudentPoints(totals)}</td>
        <td class="directory-actions">
          <button type="button" data-student-open="overview" data-student-id="${escapeHtml(student.id)}">Editar</button>
          ${group.name === "General" ? "" : `<button type="button" class="btn-danger open-only" data-remove-group-member data-group-id="${escapeHtml(group.id)}" data-student-id="${escapeHtml(student.id)}">Quitar</button>`}
        </td>
      </tr>
    `;
  });

  return `
    <div class="data-table-wrap">
      <table class="data-table">
        <thead>
          <tr>
            <th>Estudiante</th>
            <th>Rol</th>
            <th>Cursos</th>
            <th>Grupos</th>
            <th>Puntos</th>
            <th>Acciones</th>
          </tr>
        </thead>
        <tbody>
          ${rows.join("")}
        </tbody>
      </table>
    </div>
  `;
}

function renderBoard() {
  const group = allGroups(state.academic).find((item) => item.id === state.activeGroupId);
  const container = groupWorkspace?.querySelector("#group-board");
  if (!group || !container) return renderGroupsPage();
  container.innerHTML = renderGroupBoard(group);
  wireGroupBoard(container, group, renderBoard, renderMembers);
}

export function openGroupWorkspace(groupId) {
  if (!canLeaveBoard(groupId)) return;
  state.activeGroupId = groupId;
  state.groupActionStatus = "";
  state.subgroupNameStatus = "";
  renderGroupsPage();
  selectView("groups");
}

export function closeGroupWorkspace() {
  if (!canLeaveBoard(null)) return;
  state.activeGroupId = null;
  state.groupActionStatus = "";
  state.subgroupNameStatus = "";
  renderGroupsPage();
}

export async function unenrollStudent(courseId, studentId, studentName) {
  if (!window.confirm(`¿Dar de baja a ${studentName} del curso? Sale de sus grupos y deja de ver el curso.`)) return false;
  await postJson(`/api/academic/courses/${courseId}/members/remove`, { user_id: studentId });
  return true;
}

export async function removeGroupMember(groupId, studentId, origin) {
  try {
    state.studentActionStatus = "";
    state.groupActionStatus = "";
    state.subgroupNameStatus = "";
    await postJson(`/api/academic/groups/${groupId}/members/remove`, { user_id: studentId });
    if (origin === "student") {
      state.studentActionStatus = "Estudiante removido del grupo";
    } else {
      state.groupActionStatus = "Estudiante removido del grupo";
    }
    await refreshAcademic("Estudiante removido del grupo");
  } catch (error) {
    if (origin === "student") {
      const { renderStudentsPage } = await import("./students.js");
      state.studentActionStatus = error.message;
      renderStudentsPage();
    } else {
      state.groupActionStatus = error.message;
      renderGroupsPage();
    }
  }
}

async function saveGroupEdit(event) {
  event.preventDefault();
  const payload = Object.fromEntries(new FormData(event.currentTarget).entries());
  try {
    state.groupActionStatus = "";
    state.subgroupNameStatus = "";
    await postJson(`/api/academic/groups/${payload.id}`, {
      name: payload.name,
      subgroup_count: Number(payload.subgroup_count),
      group_type: payload.group_type,
      ...groupSchedulePayload(payload),
    });
    state.groupActionStatus = "Cambios guardados";
    await refreshAcademic("Grupo actualizado");
  } catch (error) {
    state.groupActionStatus = error.message;
    renderGroupsPage();
    const form = groupWorkspace?.querySelector("#group-profile-form");
    for (const [name, value] of Object.entries(payload)) if (form?.elements[name]) form.elements[name].value = value;
  }
}
