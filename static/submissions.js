import { sideData, state } from "./state.js";
import { canLeaveBoard } from "./group-board.js";
import {
  submissionList, submissionWorkspace, submissionsTitle,
  submissionsSubtitle, submissionsListTitle,
} from "./dom.js";
import { fetchJson, fetchList, postJson, postForm, deleteJson, errorText, wireFileDownloads } from "./api.js";
import { escapeHtml, format, teacherView, cssEscape, foldHtml, revealFold, formatDate, groupBy, subgroupLabel, submissionFilesHtml, tableView, unsavedFields, wireFolds } from "./lib.js";
import { RELOAD_FAILED, afterSaving, showToast, showError, viewActive } from "./toast.js";
import { domToPdf, downloadPdf, insertAfterTitle, pdfDocument, pdfFileName, pdfText } from "./pdf.js";

const filterGroupEl = () => document.querySelector("#submission-filter-group");
const filterSubgroupEl = () => document.querySelector("#submission-filter-subgroup");
const searchEl = () => document.querySelector("#submission-search");

const rounds = { teach: { requested: 0, applied: 0 }, take: { requested: 0, applied: 0 } };

export async function loadSubmissions() {
  const { side } = state;
  const round = rounds[side];
  const request = ++round.requested;
  const submissions = await fetchList("/api/submissions", side);
  if (request < round.applied) return;
  round.applied = request;
  sideData(side).submissions = submissions;
  if (side === state.side) renderSubmissionsPage();
}

export function drawSideSubmissions() {
  const search = searchEl();
  if (search) search.value = state.submissionFilters.query;
  submissionWorkspace.innerHTML = "";
  submissionList.innerHTML = "";
  renderSubmissionsPage();
  if (!state.submissions.length) submissionList.innerHTML = "";
}

export async function refreshSubmissionLabels() {
  const { loadInvitations } = await import("./invitations.js");
  await Promise.all([loadSubmissions(), loadInvitations()]);
}

export function renderSubmissionsPage() {
  const teacher = teacherView(state);
  submissionsTitle.textContent = teacher ? "Entregas" : "Mis entregas";
  submissionsSubtitle.textContent = teacher
    ? "Todas las entregas organizadas por curso y grupo."
    : "Tus entregas y el estado de correccion.";
  submissionsListTitle.textContent = teacher ? "Entregas por curso y grupo" : "Mis entregas";
  if (teacher) renderSubmissionFilters();
  wireSubmissionSearch(teacher);
  renderSubmissionList();
}

function wireSubmissionSearch(teacher) {
  const input = searchEl();
  if (!input) return;
  input.placeholder = teacher ? "Buscar alumno, práctica, curso o grupo…" : "Buscar práctica, curso o grupo…";
  input.setAttribute("aria-label", teacher ? "Buscar entregas por alumno, práctica, curso, grupo o subgrupo" : "Buscar entregas por práctica, curso, grupo o subgrupo");
  if (input.dataset.wired) return;
  input.dataset.wired = "1";
  input.value = state.submissionFilters.query;
  const search = () => {
    state.submissionFilters.query = input.value;
    renderSubmissionList();
  };
  input.addEventListener("input", (event) => {
    if (!event.isComposing) search();
  });
  input.addEventListener("compositionend", search);
}

function searched(items) {
  const query = state.submissionFilters.query;
  return tableView(items, { query, fields: searchFields, pageSize: items.length || 1 }).items;
}

const searchFields = (s) => [
  s.student_name, s.practice_name, s.course, `Grupo ${s.group_name}`,
  s.subgroup_number != null ? `Subgrupo ${s.subgroup_number} · ${s.subgroup_name ?? ""} ${s.member_count ?? ""} integrantes` : "",
  s.status, formatDate(s.submitted_at),
];

function noMatchesHtml() {
  return `<p class="submission-meta">Sin resultados para «${escapeHtml(state.submissionFilters.query.trim())}».</p>`;
}

function renderSubmissionFilters() {
  const groupEl = filterGroupEl();
  const subgroupEl = filterSubgroupEl();
  if (!groupEl || !subgroupEl) return;

  const groups = (state.academic?.courses ?? []).flatMap((c) =>
    c.groups.map((g) => ({ id: g.id, label: `${g.name} (${c.name})` })),
  );
  const currentGroup = state.submissionFilters.groupId;
  groupEl.innerHTML =
    `<option value="">Todos</option>` +
    groups
      .map((g) => `<option value="${escapeHtml(g.id)}" ${g.id === currentGroup ? "selected" : ""}>${escapeHtml(g.label)}</option>`)
      .join("");

  const subgroupNumbers = [
    ...new Set(
      state.submissions
        .filter((s) => !currentGroup || s.group_id === currentGroup)
        .map((s) => s.subgroup_number)
        .filter((n) => n != null),
    ),
  ].sort((a, b) => a - b);
  const currentSubgroup = state.submissionFilters.subgroupNumber;
  const nameOf = (n) =>
    currentGroup ? state.submissions.find((s) => s.group_id === currentGroup && s.subgroup_number === n)?.subgroup_name : null;
  subgroupEl.innerHTML =
    `<option value="">Todos</option>` +
    subgroupNumbers
      .map((n) => `<option value="${n}" ${String(n) === String(currentSubgroup) ? "selected" : ""}>${subgroupLabel(n, nameOf(n))}</option>`)
      .join("");

  if (!groupEl.dataset.wired) {
    groupEl.dataset.wired = "1";
    groupEl.addEventListener("change", () => {
      state.submissionFilters.groupId = groupEl.value;
      state.submissionFilters.subgroupNumber = "";
      renderSubmissionsPage();
    });
  }
  if (!subgroupEl.dataset.wired) {
    subgroupEl.dataset.wired = "1";
    subgroupEl.addEventListener("change", () => {
      state.submissionFilters.subgroupNumber = subgroupEl.value;
      renderSubmissionList();
    });
  }
}

export function renderSubmissionList() {
  const hasList = state.submissions.length > 0;
  const catalogPanel = submissionList.closest(".catalog-panel");

  if (state.activeSubmissionId) {
    catalogPanel?.classList.add("hidden");
    submissionWorkspace.classList.remove("hidden");
    return;
  }

  submissionWorkspace.classList.add("hidden");
  catalogPanel?.classList.remove("hidden");

  searchEl()?.classList.toggle("hidden", !hasList);
  if (!hasList) {
    submissionList.innerHTML = `<p class="submission-meta">Todavia no hay entregas.</p>`;
    return;
  }

  wireFolds(submissionList, state.folds);
  submissionList.innerHTML = teacherView(state)
    ? renderTeacherSubmissionGroups()
    : renderStudentSubmissionRows();

  submissionList.querySelectorAll(".submission-item").forEach((item) => {
    item.addEventListener("click", () => openSubmissionWorkspace(item.dataset.id));
  });
}

function filteredSubmissions() {
  const { groupId, subgroupNumber } = state.submissionFilters;
  let items = state.submissions;
  if (groupId) items = items.filter((s) => s.group_id === groupId);
  if (subgroupNumber !== "") items = items.filter((s) => String(s.subgroup_number) === String(subgroupNumber));
  return items;
}

function submissionRowHtml(item, cells) {
  return `
    <article class="submission-item submission-row ${item.id === state.activeSubmissionId ? "active" : ""}" data-id="${escapeHtml(item.id)}">
      <strong class="submission-row-practice" title="${escapeHtml(item.practice_name)}">${escapeHtml(item.practice_name)}</strong>
      <span class="submission-meta">${cells.filter(Boolean).join(" · ")}</span>
      <span class="submission-meta">${escapeHtml(formatDate(item.submitted_at))}</span>
      <span class="status ${escapeHtml(item.status)}">${escapeHtml(item.status)}</span>
    </article>
  `;
}

const subgroupCell = (item) => item.subgroup_number != null ? subgroupLabel(item.subgroup_number, item.subgroup_name) : "";

function renderStudentSubmissionRows() {
  const items = searched(state.submissions);
  if (!items.length) return noMatchesHtml();
  return items
    .map((item) => submissionRowHtml(item, [
      `Entregó ${escapeHtml(item.student_name)}`,
      `${escapeHtml(item.course)} · Grupo ${escapeHtml(item.group_name)}`,
      subgroupCell(item),
      item.member_count > 1 ? `${item.member_count} integrantes` : "",
    ]))
    .join("");
}

const countText = (n, one, many) => `${n} ${n === 1 ? one : many}`;

function submissionFold(key, title, items, body, className) {
  return foldHtml(state.folds, `submissions:${key}`, {
    className,
    open: true,
    force: Boolean(state.submissionFilters.query.trim()),
    summary: `${title} <span class="submission-meta">· ${countText(items.length, "entrega", "entregas")}</span>`,
    body,
  });
}

function renderTeacherSubmissionGroups() {
  const filtered = filteredSubmissions();
  if (filtered.length === 0) {
    return `<p class="submission-meta">No hay entregas para el filtro seleccionado.</p>`;
  }
  const items = searched(filtered);
  if (items.length === 0) return noMatchesHtml();

  const byCourse = groupBy(items, (item) => item.course_id ?? item.course);
  return Object.entries(byCourse)
    .map(([course, courseItems]) => {
      const known = (state.academic?.courses ?? []).find((c) => c.id === courseItems[0].course_id);
      const courseLabel = known ? `${known.name} (${known.term})` : courseItems[0].course;
      const byGroup = groupBy(courseItems, (item) => item.group_id ?? item.group_name);
      const groups = Object.entries(byGroup)
        .map(([groupId, groupItems]) => {
          const groupKey = `course:${course}:group:${groupId}`;
          const group = groupItems[0].group_name || "-";
          const hasSubgroups = groupItems.some((s) => s.subgroup_number != null);
          const body = hasSubgroups
            ? renderSubgroupGroups(groupKey, groupItems)
            : groupItems.map(submissionItemHtml).join("");
          return submissionFold(groupKey, `<strong>Grupo ${escapeHtml(group)}</strong>`, groupItems, body, "submission-course-group");
        })
        .join("");
      return submissionFold(`course:${course}`, `<strong>${escapeHtml(courseLabel)}</strong>`, courseItems, groups, "submission-group");
    })
    .join("");
}

function renderSubgroupGroups(groupKey, items) {
  const withSubgroup = items.filter((s) => s.subgroup_number != null);
  const withoutSubgroup = items.filter((s) => s.subgroup_number == null);
  const bySubgroup = groupBy(withSubgroup, (s) => String(s.subgroup_number));
  const subgroupBlocks = Object.entries(bySubgroup)
    .sort(([a], [b]) => Number(a) - Number(b))
    .map(([subgroupNum, subgroupItems]) => {
      const members = subgroupItems[0]?.member_count ?? subgroupItems.length;
      return submissionFold(
        `${groupKey}:sub:${subgroupNum}`,
        `${subgroupLabel(subgroupNum, subgroupItems[0]?.subgroup_name)} · ${countText(members, "integrante", "integrantes")}`,
        subgroupItems,
        subgroupItems.map(submissionItemHtml).join(""),
        "submission-subgroup-group",
      );
    })
    .join("");
  return subgroupBlocks + withoutSubgroup.map(submissionItemHtml).join("");
}

function submissionItemHtml(item) {
  return item.subgroup_number != null
    ? submissionRowHtml(item, [`Entregó ${escapeHtml(item.student_name)}`, subgroupCell(item)])
    : submissionRowHtml(item, [escapeHtml(item.student_name)]);
}

function reviewFormValues() {
  const form = submissionWorkspace.querySelector(".review-form");
  if (!form) return [];
  return [...form.elements]
    .filter((field) => field.name)
    .map((field) => [field.name, field.type === "checkbox" ? field.checked : field.value]);
}

let heldReview = [];

function holdReview() {
  heldReview = [...heldReview, ...unsavedFields(submissionWorkspace.querySelector(".review-form"))];
}

function restoreReviewForm(values) {
  const form = submissionWorkspace.querySelector(".review-form");
  if (!form) return;
  for (const [name, value] of values) {
    const field = form.elements[name];
    if (field?.type === "checkbox") field.checked = value;
    else if (field) field.value = value;
  }
}

function submissionPdf(submission) {
  const course = state.academic?.courses.find((c) => c.id === submission.course_id);
  const content = insertAfterTitle(domToPdf(submissionWorkspace), {
    text: pdfText(`Entregada: ${formatDate(submission.submitted_at)}`),
    margin: [0, 0, 0, 3],
  });
  return pdfDocument({
    title: submission.practice_name,
    header: course ? `${course.name} (${course.term})` : submission.course,
    content,
  });
}

function submissionPdfName({ practice_name, group_name, subgroup_number, subgroup_name, student_name }) {
  const subgroup = subgroup_number == null ? "" : ` ${subgroup_name ? `${subgroup_number} · ${subgroup_name}` : `Subgrupo ${subgroup_number}`}`;
  return pdfFileName("entrega", pdfText(practice_name), pdfText(`${group_name}${subgroup}`), subgroup_number == null ? pdfText(student_name) : "");
}

function renderWorkspaceShell(notice, retry) {
  submissionWorkspace.innerHTML = `
    <div class="workspace-head">
      <button type="button" class="back-link" id="submission-workspace-back">Volver al listado</button>
    </div>
    ${notice ? `<div class="edit-banner" id="submission-load-error" role="alert">
      <span>${escapeHtml(notice)}</span>
      <button type="button" id="submission-load-retry">Reintentar</button>
    </div>` : ""}
    <div id="submission-detail-body"></div>
  `;
  submissionWorkspace.querySelector("#submission-workspace-back").addEventListener("click", closeSubmissionWorkspace);
  submissionWorkspace.querySelector("#submission-load-retry")?.addEventListener("click", retry);
}

function addPdfButton() {
  if (submissionWorkspace.querySelector("#submission-pdf")) return;
  const button = document.createElement("button");
  button.type = "button";
  button.id = "submission-pdf";
  button.dataset.pdfSkip = "";
  button.textContent = "Descargar PDF";
  button.disabled = pdfBlocked();
  button.addEventListener("click", () => downloadSubmissionPdf(button));
  submissionWorkspace.querySelector(".workspace-head").append(button);
}

async function renderSubmission(id, submission, definition) {
  const definitionFailed = submission.entry_mode === "form" && !definition;
  renderWorkspaceShell(
    definitionFailed ? "No se pudo cargar la definición de la práctica: algunos resultados pueden verse incompletos." : null,
    () => retryDefinition(id),
  );
  const detailBody = submissionWorkspace.querySelector("#submission-detail-body");
  const { renderAnalysis } = await import("./analysis.js");
  if (!detailBody.isConnected || state.activeSubmissionId !== id) return;
  renderAnalysis(detailBody, submission, teacherView(state), definition);
  addPdfButton();
}

function retryDefinition(id) {
  return trackWorkspaceTask(id, reloadDefinition(id));
}

async function reloadDefinition(id) {
  let definition;
  try {
    definition = await fetchJson(`/api/submissions/${encodeURIComponent(id)}/definition`);
  } catch (error) {
    showToast(`No se pudo cargar la definición: ${error.message}`, "error");
    return;
  }
  if (state.activeSubmissionId !== id) return;
  const values = reviewFormValues();
  await renderSubmission(id, state.activeSubmission, definition);
  restoreReviewForm(values);
}

export async function openSubmissionWorkspace(id, side = state.side) {
  if (side !== state.side) return;
  return trackWorkspaceTask(id, loadSubmissionWorkspace(id));
}

export async function reopenAfterSaving(id, side, done) {
  showToast(done, "success");
  try {
    if (side === state.side && state.activeSubmissionId === id && viewActive("submissions")) await openSubmissionWorkspace(id);
    else await loadSubmissions();
  } catch {
    showToast(RELOAD_FAILED, "error");
  }
}

async function loadSubmissionWorkspace(id) {
  if (!canLeaveBoard(null)) return;
  const reopening = state.activeSubmissionId === id;
  if (!reopening) heldReview = [];
  state.activeSubmissionId = id;
  const [{ selectView }, { academicReady }] = await Promise.all([import("./navigation.js"), import("./academic.js")]);
  if (state.activeSubmissionId !== id) return;
  if (reopening) holdReview();
  const courses = academicReady();
  selectView("submissions");
  renderSubmissionsPage();
  submissionWorkspace.innerHTML = `
    <span class="skeleton skeleton-line" style="width: 55%"></span>
    <span class="skeleton skeleton-line"></span>
    <span class="skeleton skeleton-line" style="width: 80%"></span>
  `;

  const previous = state.activeSubmission;
  let submission;
  try {
    submission = await fetchJson(`/api/submissions/${id}`);
  } catch (error) {
    if (state.activeSubmissionId === id) {
      renderWorkspaceShell(`No se pudo abrir la entrega: ${error.message}`, () => openSubmissionWorkspace(id));
    }
    return;
  }
  if (state.activeSubmissionId !== id) return;
  if (state.activeSubmission !== previous) return loadSubmissionWorkspace(id);
  state.activeSubmission = submission;

  let definition = null;
  if (submission.entry_mode === "form") {
    try {
      definition = await fetchJson(`/api/submissions/${encodeURIComponent(submission.id)}/definition`);
    } catch {
      definition = null;
    }
  }
  await courses;
  if (state.activeSubmissionId !== id) return;
  holdReview();
  await renderSubmission(id, state.activeSubmission, definition);
  if (state.activeSubmissionId !== id || !submissionWorkspace.querySelector(".review-form")) return;
  restoreReviewForm(heldReview);
  heldReview = [];
}

export function closeSubmissionWorkspace() {
  const row = state.activeSubmissionId && submissionList.querySelector(`.submission-item[data-id="${cssEscape(state.activeSubmissionId)}"]`);
  if (row) revealFold(row, state.folds);
  state.activeSubmissionId = null;
  state.activeSubmission = null;
  renderSubmissionsPage();
}

export function submissionHeader(submission) {
  const members = submission.members ?? [];
  const subgroup = submission.subgroup_number != null ? ` · ${subgroupLabel(submission.subgroup_number, submission.subgroup_name)}` : "";
  const memberList = members.length
    ? members
        .map(
          (m) =>
            `${escapeHtml(m.display_name)}${m.role === "owner" ? " ★" : ""}${m.status !== "accepted" ? ` <span class="submission-meta">(${escapeHtml(m.status)})</span>` : ""}`,
        )
        .join(", ")
    : escapeHtml(submission.student_name);
  return `
    <div>
      <h3>${escapeHtml(submission.practice_name)}</h3>
      <p class="submission-meta">
        ${memberList} — Grupo ${escapeHtml(submission.group_name)}${subgroup} — ${escapeHtml(submission.course)}
      </p>
      <span class="status ${escapeHtml(submission.status)}">${escapeHtml(submission.status)}</span>
    </div>`;
}

export function teacherCommentMarkup(submission) {
  const comment = (submission.teacher_comment ?? "").trim();
  const staff = teacherView(state);
  const max = submission.report_item ? ` / ${format(submission.report_item.max_points)}` : "";
  const grade = staff
    ? submission.score != null && `${format(submission.score)}${max}`
    : submission.report_grade && `${format(submission.report_grade.raw_points)} / ${format(submission.report_grade.max_points)}`;
  if (!comment && !grade) return "";
  const score = grade ? ` <span class="teacher-comment-score">Nota: ${grade}</span>` : "";
  const draft = staff && submission.status === "pendiente" && comment;
  const skip = draft ? " data-pdf-skip" : "";
  const label = !comment ? "Informe" : draft ? "Comentario del docente (borrador)" : "Comentario del docente";
  const head = draft && grade ? `<span data-pdf-skip>${label}</span>` : label;
  return `
    <div class="teacher-comment"${draft && !grade ? skip : ""}>
      <div class="teacher-comment-head">${head}${score}</div>
      ${comment ? `<p class="teacher-comment-body"${skip}>${escapeHtml(comment)}</p>` : ""}
    </div>`;
}

export function studentCommentMarkup(submission) {
  const comment = (submission.student_comment ?? "").trim();
  if (!comment) return "";
  return `
    <div class="teacher-comment">
      <div class="teacher-comment-head">Observaciones del estudiante</div>
      <p class="teacher-comment-body">${escapeHtml(comment)}</p>
    </div>`;
}

export function editBannerMarkup(submission) {
  if (!submission.can_edit || !submission.editable_until) return "";
  const until = new Date(submission.editable_until);
  const remainingMs = until.getTime() - Date.now();
  if (remainingMs <= 0) return "";
  const mins = Math.floor(remainingMs / 60000);
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  const left = h > 0 ? `${h} h ${m} min` : `${m} min`;
  return `<div class="edit-banner" data-submission-id="${escapeHtml(submission.id)}" data-pdf-skip>
    <div>Podés editar esta entrega hasta el ${escapeHtml(formatDate(submission.editable_until))} — te quedan ${left}.</div>
    <div class="edit-banner-actions">
      <button type="button" class="edit-submission-btn">Editar entrega</button>
      <button type="button" class="cancel-submission-btn">Cancelar entrega</button>
      <span class="edit-banner-status inline-status" role="status"></span>
    </div>
  </div>`;
}

function reportScoreField(submission) {
  const item = submission.report_item;
  if (!item) {
    const stored = submission.score == null ? "" : `
      <p class="review-stored-score">Puntos guardados: ${format(submission.score)}
        <button type="button" data-clear-score class="btn-danger">Quitar puntos</button></p>`;
    return `<div><p class="submission-meta review-no-item" data-pdf-skip>Esta práctica no tiene un ítem de informe en el esquema de calificación; vinculalo para calificar el informe.</p>${stored}</div>`;
  }
  return `
    <label>
      Puntos
      <span class="review-score">
        <input name="score" type="number" min="0" max="${item.max_points}" step="any" value="${submission.score ?? ""}" />
        de ${format(item.max_points)}
      </span>
      <small class="submission-meta" data-pdf-skip>Pasa a la libreta cuando la revisión está aprobada</small>
      ${(submission.manual_report_members ?? []).map((name) => `<small class="submission-meta review-manual-member" data-pdf-skip>${escapeHtml(name)} tiene una nota manual en la libreta; no se reemplaza</small>`).join("")}
    </label>`;
}

export function renderReviewForm(submission) {
  return `
    <form class="review-form" data-stored-score="${submission.score ?? ""}">
      <div class="review-row">
        <label>
          Estado
          <select name="status">
            ${["pendiente", "observada", "aprobada"]
              .map(
                (status) =>
                  `<option value="${status}" ${status === submission.status ? "selected" : ""}>${status}</option>`,
              )
              .join("")}
          </select>
        </label>
        ${reportScoreField(submission)}
      </div>
      <label>
        Comentario docente
        <textarea name="teacher_comment" aria-describedby="review-comment-hint-${escapeHtml(submission.id)}">${escapeHtml(submission.teacher_comment ?? "")}</textarea>
      </label>
      <span class="submission-meta" id="review-comment-hint-${escapeHtml(submission.id)}" data-pdf-skip>El estudiante ve el comentario cuando la entrega está observada o aprobada.</span>
      <label class="review-visibility">
        <input type="checkbox" name="results_visible" ${submission.results_visible_to_student ? "checked" : ""} />
        Mostrar el calculo automatico al estudiante
      </label>
      <div class="review-actions">
        <button type="submit">Guardar correccion</button>
        <span class="submission-meta">${submission.reviewed_at && submission.status !== "pendiente" ? `Revisada: ${escapeHtml(formatDate(submission.reviewed_at))}` : ""}</span>
        <span class="review-status inline-status" role="status" data-pdf-skip></span>
      </div>
    </form>
  `;
}

export function wireReviewForm(form, submission, definition = null) {
  if (!form) return;
  form.addEventListener("submit", (event) => saveReview(event, submission.id, definition));
  form.querySelector("[data-clear-score]")?.addEventListener("click", async (event) => {
    const button = event.currentTarget;
    const stored = {
      status: submission.status,
      teacher_comment: submission.teacher_comment,
      results_visible: submission.results_visible_to_student,
      score: null,
    };
    button.disabled = true;
    try {
      await sendReview(form, submission.id, stored, definition);
    } finally {
      button.disabled = false;
    }
  });
}

function saveReview(event, id, definition = null) {
  event.preventDefault();
  const form = event.currentTarget;
  const payload = Object.fromEntries(new FormData(form).entries());
  const score = form.elements.score ? payload.score : form.dataset.storedScore;
  payload.score = score === "" ? null : Number(score);
  payload.results_visible = form.querySelector('[name="results_visible"]').checked;
  return sendReview(form, id, payload, definition);
}

function sendReview(form, id, payload, definition) {
  return trackWorkspaceTask(id, postReview(form, id, payload, definition));
}

async function postReview(form, id, payload, definition) {
  let updated;
  try {
    updated = await postJson(`/api/submissions/${id}/review`, payload);
  } catch (error) {
    const status = form.querySelector(".review-status");
    if (status) status.textContent = error.message;
    showToast(`No se guardó la revisión: ${error.message}`, "error");
    return;
  }
  if (state.activeSubmissionId === id) {
    state.activeSubmission = updated;
    heldReview = [];
    const detailBody = submissionWorkspace?.querySelector("#submission-detail-body");
    if (detailBody) {
      const { renderAnalysis } = await import("./analysis.js");
      renderAnalysis(detailBody, updated, true, definition);
    }
  }
  await afterSaving(loadSubmissions()).catch(showError);
}

const uploadingAttachments = new Set();
const lastSubmissionFiles = new Map();

function setFilesBusy(box, busy) {
  box.toggleAttribute("aria-busy", busy);
  box.querySelectorAll("input, button").forEach((el) => { el.disabled = busy; });
  if (!busy && uploadingAttachments.has(box.dataset.submissionId)) {
    box.querySelector('.submission-file-form button[type="submit"]')?.setAttribute("disabled", "");
  }
}

const workspaceTasks = new Map();
let generating = false;

export const pdfBlocked = () => generating || [...workspaceTasks.values()].includes(state.activeSubmissionId);

function syncPdfButton() {
  const button = submissionWorkspace?.querySelector("#submission-pdf");
  if (button) button.disabled = pdfBlocked();
}

export function downloadSubmissionPdf(button) {
  const submission = state.activeSubmission;
  generating = true;
  return Promise.resolve()
    .then(() => downloadPdf(button, () => submissionPdf(submission), submissionPdfName(submission)))
    .catch(showError)
    .finally(() => {
      generating = false;
      syncPdfButton();
    });
}

export function trackWorkspaceTask(id, promise) {
  workspaceTasks.set(promise, id);
  syncPdfButton();
  const settle = () => {
    workspaceTasks.delete(promise);
    syncPdfButton();
  };
  promise.then(settle, settle);
  return promise;
}

function refreshSubmissionFiles(id, options) {
  return trackWorkspaceTask(id, reloadSubmissionFiles(id, options));
}

async function reloadSubmissionFiles(id, { recheck = false } = {}) {
  const boxes = () => [...document.querySelectorAll(".submission-files-box")].filter((b) => b.dataset.submissionId === id);
  boxes().forEach((b) => setFilesBusy(b, true));
  let canAttach = null;
  if (recheck) {
    try {
      canAttach = Boolean((await fetchJson(`/api/submissions/${encodeURIComponent(id)}`)).can_attach);
    } catch {
      canAttach = false;
    }
  }
  return Promise.all(boxes().map((b) => loadSubmissionFiles(b, { id, can_attach: canAttach ?? b.dataset.canAttach === "true" })));
}

export function renderSubmissionFiles(box, submission) {
  return trackWorkspaceTask(submission.id, loadSubmissionFiles(box, submission));
}

async function loadSubmissionFiles(box, submission) {
  if (!box) return;
  const id = submission.id;
  const url = `/api/submissions/${encodeURIComponent(id)}/files`;
  const request = String(Number(box.dataset.filesRequest ?? 0) + 1);
  box.dataset.filesRequest = request;
  box.dataset.submissionId = id;
  box.dataset.canAttach = String(Boolean(submission.can_attach));
  setFilesBusy(box, true);
  let files;
  let canAttach = Boolean(submission.can_attach);
  try {
    files = await fetchJson(url);
  } catch (error) {
    if (box.dataset.filesRequest !== request || !box.isConnected) return;
    if (box.dataset.loaded) {
      showError(new Error(`No se pudieron cargar los adjuntos: ${error.message}`));
      files = lastSubmissionFiles.get(id);
      canAttach = false;
    } else {
      box.innerHTML = `<h4 class="measurement-section-title">Adjuntos</h4><p class="submission-meta">No se pudieron cargar los adjuntos: ${escapeHtml(error.message)}</p>`;
      box.classList.remove("hidden");
    }
    if (!files) {
      setFilesBusy(box, false);
      return;
    }
  }
  if (box.dataset.filesRequest !== request || !box.isConnected) return;
  lastSubmissionFiles.set(id, files);
  box.removeAttribute("aria-busy");
  box.dataset.loaded = "true";
  const html = submissionFilesHtml(files, { canAttach, uploading: uploadingAttachments.has(id) });
  box.innerHTML = html;
  box.classList.toggle("hidden", !html);
  wireFileDownloads(box, showError);
  let failed = false;
  const refresh = () => refreshSubmissionFiles(id, { recheck: failed });
  box.querySelectorAll("[data-file-delete]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const name = files.find((f) => f.id === btn.dataset.fileDelete)?.original_name ?? "este adjunto";
      if (!window.confirm(`¿Borrar ${name}? Esta acción no se puede deshacer.`)) return;
      btn.disabled = true;
      await trackWorkspaceTask(id, (async () => {
        try {
          await deleteJson(`${url}/${encodeURIComponent(btn.dataset.fileDelete)}`);
          lastSubmissionFiles.set(id, (lastSubmissionFiles.get(id) ?? files).filter((f) => f.id !== btn.dataset.fileDelete));
          showToast("Adjunto borrado", "success");
        } catch (error) {
          failed = true;
          showError(error);
        }
        await refresh();
      })());
    });
  });
  box.querySelector(".submission-file-form")?.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (uploadingAttachments.has(id)) return;
    const form = event.currentTarget;
    if ((form.elements.file.files[0]?.size ?? 0) > 10 * 1024 * 1024) {
      showError(new Error("el archivo supera los 10 MB"));
      return;
    }
    uploadingAttachments.add(id);
    form.querySelector('button[type="submit"]').disabled = true;
    await trackWorkspaceTask(id, (async () => {
      try {
        const file = await postForm(url, new FormData(form));
        lastSubmissionFiles.set(id, [...(lastSubmissionFiles.get(id) ?? files), file]);
        showToast(`Adjunto subido: ${file.original_name}`, "success");
      } catch (error) {
        failed = true;
        showError(error);
      } finally {
        uploadingAttachments.delete(id);
      }
      await refresh();
    })());
  });
}

document.querySelector("#refresh-submissions")?.addEventListener("click", loadSubmissions);
