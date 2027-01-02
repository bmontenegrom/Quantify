import { sideData, state, courseResultFormat } from "./state.js";
import { canLeaveBoard } from "./group-board.js";
import {
  courseSelect, groupSelect, practiceSelect, subgroupSelect,
  measurementFields, practiceFilesBox, latestResult, submitStatus, submitButton,
  practicaTitle, practicaSubtitle, practicePartTabs, submissionForm, studentComment,
} from "./dom.js";
import { fetchJson, fetchList, postJson, deleteJson, send, readJson, wireFileDownloads } from "./api.js";
import { afterSaving, showToast, showError, viewActive } from "./toast.js";
import {
  uLabel, definitionExpansion, exactNumber, unitText,
  escapeHtml, symbolHtml, setDisplaySymbols, setResultFormat, inlineMathHtml, unitHtml, teacherView,
  validateMeasurements,
  draftMeasurementsByQuantity, prefillByQuantity, submissionMeasurements, draftedKeys, hasUncertainty, comparisonPairs, exampleMeasurements, POINT_KINDS,
  determinationsFor, expandDeterminationResults, cssEscape, symbolPart, groupError, subgroupLabel,
  openCourses, practiceFilesHtml, dueLabel, applyDueLock, setOtherDisabled, lateDraftMessage, dueGroupId, withDueDate, editingLate, nearly, draftInUnits, sameValue, unitChangeNote, unitKey, toDeclared,
} from "./lib.js";
import { loadSubmissions, openSubmissionWorkspace } from "./submissions.js";
import {
  givenValueInputHtml, fixedGivenHtml, isFixedGiven, groupBySections, renderReplicaInput, quantityUnits, inputUnits, unitSelectHtml, toDeclaredUnit, restoreUnitChoices, definitionUnits, offerPreviousUnits, fromDeclaredUnit, populateScaleOptions,
  replicaInputHtml, cellReplicaValues, definitionSections, definitionParts, formPracticeVersion,
  formHelpHtml, partHelpHtml, columnSections, instrumentSelectorsHtml, wireInstrumentSelectors, appreciationPayload, selectedScale, syncAppreciationField, savedAppreciation, lostAppreciationNote, appreciationValidity,
  retiredInstrumentNote,
} from "./forms-shared.js";
import {
  chronoHelperSectionHtml, wireChronoHelpers, needsChronoHelper, chronoKeyFor,
  wireChronometerWidget, chronoWidgetInnerHtml,
} from "./forms-chrono.js";
import {
  renderSeriesTable, collectSeriesPointResults, seriesRowHtml, wireSeriesRemove,
  refreshSeries, SERIES_INITIAL_ROWS,
} from "./forms-series.js";
import { draftKey, formDraft, storeDraft, loadDraft, clearDraft, saveDraft, scheduleDraftSave, flushDraftSave, forgetOtherChronos, restoreChronoDraft } from "./forms-draft.js";

export function quantityNameHtml(q) {
  const base = inlineMathHtml(q.name);
  if (q.label_mode === "simbolo") {
    return `${symbolHtml(q.symbol)} <span class="submission-meta">${base}</span>`;
  }
  if (q.label_mode === "nombre_simbolo") {
    return `${base} ${symbolHtml(q.symbol)}`;
  }
  return base;
}

function renderCourseOptions(courses) {
  courseSelect.innerHTML = courses.length
    ? courses
        .map((course) => `<option value="${escapeHtml(course.id)}">${escapeHtml(course.name)} (${escapeHtml(course.term)})</option>`)
        .join("")
    : `<option value="">Sin cursos asignados</option>`;
}

const hasOption = (select, value) => [...select.options].some((o) => o.value === value);

export function selectCourse(courseId) {
  const groupId = groupSelect.value;
  if (!hasOption(courseSelect, courseId)) renderCourseOptions(openCourses(state.academic));
  courseSelect.value = courseId;
  updateStudentSelectors({ autoLoad: false });
  const kept = [groupId, state.user?.default_group_id].find((id) => id && hasOption(groupSelect, id));
  if (!kept) return;
  groupSelect.value = kept;
  updateSubgroupSelector();
}

let drawnSide = null;
let leftSelection = null;

const currentSelection = () => ({ courseId: courseSelect.value, groupId: groupSelect.value, practiceId: practiceSelect.value });

export function leaveForm() {
  flushDraftSave();
  if (state.side === "take") leftSelection = currentSelection();
  latestFormRequest++;
  state.practiceForm = null;
  delete measurementFields.dataset.practiceId;
  delete measurementFields.dataset.groupId;
  measurementFields.innerHTML = "";
  latestResult.classList.add("hidden");
  latestResult.innerHTML = "";
  submitStatus.textContent = "";
  studentComment.value = "";
  practicaTitle.textContent = "Nueva entrega";
  practicaSubtitle.textContent = DEFAULT_SUBTITLE;
  renderPartTabs(null);
  renderPracticeFiles(null);
}

function keepSelection(kept, arriving) {
  courseSelect.value = kept.courseId;
  const picked = pickedSubgroup();
  updateStudentSelectors({ autoLoad: false });
  if (hasOption(groupSelect, kept.groupId)) groupSelect.value = kept.groupId;
  if (hasOption(practiceSelect, kept.practiceId)) practiceSelect.value = kept.practiceId;
  redrawSubgroups(picked);
  syncDueState();
  if (arriving || (groupSelect.value === kept.groupId && practiceSelect.value === kept.practiceId)) return;
  loadSubmissionForm().catch(showError);
}

export function renderStudentSelectors() {
  const courses = openCourses(state.academic);
  if (state.draftPreviewPracticeId) {
    const chosen = courseSelect.value;
    renderCourseOptions(courses);
    if (hasOption(courseSelect, chosen)) courseSelect.value = chosen;
    return;
  }
  const arriving = drawnSide !== state.side;
  const kept = arriving ? leftSelection : currentSelection();
  drawnSide = state.side;
  renderCourseOptions(courses);
  if (state.side === "take" && courses.some((course) => course.id === kept?.courseId)) {
    keepSelection(kept, arriving);
    return;
  }

  const defaultGroupId = state.user?.default_group_id;
  if (defaultGroupId) {
    const defaultCourse = courses.find((c) => c.groups.some((g) => g.id === defaultGroupId));
    if (defaultCourse) courseSelect.value = defaultCourse.id;
  }

  updateStudentSelectors({ autoLoad: false });

  if (defaultGroupId && groupSelect.querySelector(`option[value="${CSS.escape(defaultGroupId)}"]`)) {
    groupSelect.value = defaultGroupId;
    updateSubgroupSelector();
    syncDueState();
  }
  loadSubmissionForm().catch(showError);
}

export function updateStudentSelectors({ autoLoad = true } = {}) {
  const course = selectedCourse();
  groupSelect.innerHTML = course?.groups.length
    ? course.groups.map((group) => `<option value="${escapeHtml(group.id)}">${escapeHtml(group.name)}</option>`).join("")
    : `<option value="">Sin grupos</option>`;
  practiceSelect.innerHTML = course?.practices.length
    ? course.practices
        .map((practice) => `<option value="${escapeHtml(practice.id)}">${escapeHtml(practice.name)}</option>`)
        .join("")
    : `<option value="">Sin practicas habilitadas</option>`;
  if (state.draftPreviewPracticeId) selectDraftPreviewPractice();
  else syncDueState();
  updateSubgroupSelector();
  if (autoLoad) loadSubmissionForm().catch(showError);
}

export function updateSubgroupSelector() {
  if (!subgroupSelect) return;
  const group = selectedCourse()?.groups.find((item) => item.id === groupSelect.value);
  const assignment = selectedSubgroupAssignment();
  const profileSubgroup = group?.member_subgroups?.[state.user?.id] ?? null;
  const subgroupCount = group?.subgroup_count ?? 0;
  const unknown = !assignment && profileSubgroup == null;
  const canPick = profileSubgroup == null && (!assignment || assignment.self_assigned);
  subgroupSelect.innerHTML = subgroupCount
    ? (unknown ? `<option value="" selected>— elegí subgrupo —</option>` : "") +
      Array.from({ length: subgroupCount }, (_, index) => {
        const subgroupNumber = index + 1;
        const selected =
          assignment?.subgroup_number === subgroupNumber ||
          (!assignment && subgroupNumber === profileSubgroup);
        return `<option value="${subgroupNumber}" ${selected ? "selected" : ""}>${subgroupLabel(subgroupNumber, group.subgroup_names?.[subgroupNumber])}</option>`;
      }).join("")
    : `<option value="">Sin subgrupos</option>`;
  subgroupSelect.disabled = !subgroupCount || !canPick;
}

function findGroup(groupId) {
  return state.academic?.courses.flatMap((course) => course.groups).find((item) => item.id === groupId);
}

function selectedDue(practiceId) {
  if (teacherView(state) || state.draftPreviewPracticeId) return null;
  return findGroup(dueGroupId(state, groupSelect.value))?.due_dates?.[practiceId] ?? null;
}

function syncDueState() {
  const practices = state.draftPreviewPracticeId ? [] : selectedCourse()?.practices ?? [];
  for (const option of practiceSelect.options) {
    const practice = practices.find((item) => item.id === option.value);
    if (!practice) continue;
    const label = dueLabel(selectedDue(practice.id));
    option.textContent = label ? `${practice.name} — ${label}` : practice.name;
  }
  if (!submitButton) return;
  const late = editingLate(state, dueLabel(selectedDue(practiceSelect.value)) === "Plazo vencido");
  applyDueLock(submitButton, late, state.editingSubmissionId ? "Guardar cambios" : "Entregar");
}

export function selectedCourse() {
  return state.academic?.courses.find((course) => course.id === courseSelect.value);
}

export function selectedSubgroupAssignment() {
  const course = selectedCourse();
  return course?.subgroup_assignments?.find(
    (assignment) =>
      assignment.user_id === state.user?.id &&
      assignment.group_id === groupSelect.value &&
      assignment.practice_id === practiceSelect.value,
  );
}

const DEFAULT_SUBTITLE = practicaSubtitle?.textContent ?? "";
let latestFormRequest = 0;
let unloadedPreview = null;
const previewChronoKey = (practiceId) => `preview:${practiceId}`;

export async function loadSubmissionForm(prepare) {
  if (!measurementFields) return;
  flushDraftSave();
  const request = ++latestFormRequest;
  delete measurementFields.dataset.practiceId;
  delete measurementFields.dataset.groupId;
  setFormLoading(true);
  try {
    if (prepare) await prepare();
    if (request === latestFormRequest) await buildSubmissionForm(request);
  } finally {
    if (request === latestFormRequest) setFormLoading(false);
  }
}

function setFormLoading(loading) {
  measurementFields.inert = loading;
  if (submitButton) submitButton.inert = loading;
  if (studentComment) studentComment.inert = loading || !state.practiceForm;
}

const inFlight = new Set();

function submissionKey() {
  if (state.draftPreviewPracticeId) return null;
  return state.editingSubmissionId ?? `${groupSelect.value}:${practiceSelect.value}`;
}

const sendingText = () => (state.editingSubmissionId ? "Guardando cambios..." : "Entregando...");

function syncSubmitLock() {
  if (submitButton) setOtherDisabled(submitButton, inFlight.has(submissionKey()));
}

async function buildSubmissionForm(request) {
  const previewing = Boolean(state.draftPreviewPracticeId);
  if (teacherView(state) && !previewing) {
    renderPracticeFiles(null);
    if (practicaSubtitle) practicaSubtitle.textContent = DEFAULT_SUBTITLE;
    return;
  }
  draftPreviewRequest++;
  latestResult.classList.add("hidden");
  const fillButton = document.querySelector("#draft-preview-fill");
  if (fillButton) fillButton.disabled = true;
  const practiceId = practiceSelect.value;
  if (state.editingSubmissionId && state.editingPracticeId !== practiceId) exitEditMode();
  const chronoKey = previewing ? previewChronoKey(practiceId) : state.editingSubmissionId ? null : draftKey();
  forgetOtherChronos(chronoKey);
  syncSubmitLock();
  submitStatus.textContent = inFlight.has(submissionKey()) ? sendingText() : "";
  if (!state.editingSubmissionId && studentComment) studentComment.value = "";
  const courseId = courseSelect.value;
  const instrumentsCourseId = (state.editingSubmissionId && state.prefillCourseId) || courseId;
  const practice = (previewing ? state.practices : selectedCourse()?.practices)?.find((p) => p.id === practiceId);
  if (practicaTitle) {
    const practiceName = practice?.name ?? "Nueva entrega";
    practicaTitle.textContent = state.editingSubmissionId ? `Editar — ${practiceName}` : practiceName;
  }
  if (practicaSubtitle) practicaSubtitle.textContent = DEFAULT_SUBTITLE;
  if (submitButton) submitButton.textContent = state.editingSubmissionId ? "Guardar cambios" : "Entregar";
  if (previewing) {
    if (practicaTitle) practicaTitle.textContent = `Probar el borrador — ${practice?.name ?? practiceId}`;
    if (submitButton) submitButton.textContent = "Calcular";
  }
  syncDueState();
  renderPartTabs(practiceId);
  if (!practiceId || (!courseId && !previewing)) {
    renderPracticeFiles(null);
    state.practiceForm = null;
    measurementFields.innerHTML = "";
    return;
  }
  renderPracticeFiles(practiceId);

  const carried =
    previewing && state.practiceForm?.definition.practice_id === practiceId
      ? JSON.parse(JSON.stringify(formDraft()))
      : previewing && unloadedPreview?.practiceId === practiceId
        ? unloadedPreview.carried
        : null;
  try {
    let report = "free";
    if (!state.editingSubmissionId && !previewing) {
      report = await checkExistingReport(practiceId, request);
      if (report === "blocked" || request !== latestFormRequest) return;
    }
    const [definition, instruments] = await Promise.all([
      fetchJson(
        previewing
          ? `/api/practices/${encodeURIComponent(practiceId)}/definition`
          : state.editingSubmissionId && state.editingPracticeId === practiceId
            ? `/api/submissions/${encodeURIComponent(state.editingSubmissionId)}/definition`
            : `/api/practices/${encodeURIComponent(practiceId)}/definition?published=true`,
      ),
      instrumentsCourseId
        ? fetchJson(`/api/instruments?course_id=${encodeURIComponent(instrumentsCourseId)}`)
        : null,
    ]);
    if (request !== latestFormRequest) return;
    state.practiceForm = {
      definition,
      instruments: instruments ?? [],
      courseId: instruments ? instrumentsCourseId : null,
    };
    if (practicaSubtitle) practicaSubtitle.textContent = definition.description || DEFAULT_SUBTITLE;
    const draft = applicableDraft() ?? carried;
    offerPreviousUnits(definition, draft);
    restoreChronoDraft(draft?.chrono, chronoKey);
    renderPartTabs(practiceId);
    renderMeasurementFields(draft);
    applyPrefill();
    const units = definitionUnits(definition);
    const saved = draftInUnits(draft, units);
    applyDraftPrefill(saved);
    restoreUnitChoices(measurementFields, saved, units);
    applyPartVisibility();
    measurementFields.dataset.practiceId = practiceId;
    measurementFields.dataset.groupId = groupSelect.value;
    if (fillButton && previewing) fillButton.disabled = false;
    unloadedPreview = null;
    if (report === "denied") {
      setFormLoading(false);
      showFormNotice(SUBMIT_DENIED);
    }
  } catch (error) {
    if (request !== latestFormRequest) return;
    state.practiceForm = null;
    if (previewing) unloadedPreview = { practiceId, carried };
    if (state.editingSubmissionId && studentComment) studentComment.value = state.editPrefillComment ?? "";
    renderPartTabs(null);
    measurementFields.innerHTML = "";
    setFormLoading(false);
    showFormNotice(error.message, loadSubmissionForm);
  }
}

function focusForm() {
  if (document.activeElement !== document.body) return;
  const timing = state.practiceForm && [...state.chronometers.values()].some((c) => c.state === "running");
  const usable = (selector) => [...measurementFields.querySelectorAll(selector)].find((el) => el.checkVisibility());
  const control = timing ? null : usable("[data-form-retry]") ?? usable("input:enabled, select:enabled, textarea:enabled") ?? usable("button:enabled");
  if (!control) measurementFields.tabIndex = -1;
  (control ?? measurementFields).focus();
}

let latestFilesRequest = 0;

async function renderPracticeFiles(practiceId) {
  if (!practiceFilesBox) return;
  const request = ++latestFilesRequest;
  if (practiceFilesBox.dataset.practiceId !== practiceId) {
    practiceFilesBox.classList.add("hidden");
    practiceFilesBox.innerHTML = "";
    delete practiceFilesBox.dataset.practiceId;
  }
  if (!practiceId) return;
  let files = null;
  try {
    const response = await send(`/api/practices/${encodeURIComponent(practiceId)}/files`);
    if (response.ok) files = await readJson(response);
    else if (response.status === 403 || response.status === 404) files = [];
  } catch {
    files = null;
  }
  if (request !== latestFilesRequest) return;
  practiceFilesBox.dataset.practiceId = practiceId;
  const title = `<h4 class="measurement-section-title">Guías de la práctica</h4>`;
  if (files === null) {
    practiceFilesBox.innerHTML = `${title}<p class="submission-meta">No se pudieron cargar las guías. <button type="button" class="link-button" data-files-retry>Reintentar</button></p>`;
    practiceFilesBox.querySelector("[data-files-retry]").addEventListener("click", () => renderPracticeFiles(practiceId));
    practiceFilesBox.classList.remove("hidden");
    return;
  }
  const list = practiceFilesHtml(files);
  if (!list) {
    practiceFilesBox.classList.add("hidden");
    practiceFilesBox.innerHTML = "";
    return;
  }
  practiceFilesBox.innerHTML = `${title}${list}`;
  wireFileDownloads(practiceFilesBox, showError);
  practiceFilesBox.classList.remove("hidden");
}

async function checkExistingReport(practiceId, request) {
  const groupId = groupSelect.value;
  const subgroupNum = Number(subgroupSelect.value);
  if (!groupId) return "free";
  const subgroup = subgroupNum ? `&subgroup_number=${subgroupNum}` : "";
  const existing = await fetchJson(
    `/api/submissions/existing?practice_id=${encodeURIComponent(practiceId)}&group_id=${encodeURIComponent(groupId)}${subgroup}`,
  ).catch((error) => {
    if (error.status !== 403) throw error;
    return "denied";
  });
  if (request !== latestFormRequest) return "blocked";
  if (existing === "denied") return existing;
  if (existing && "due_date" in existing) {
    const group = findGroup(groupId);
    if (group) group.due_dates = withDueDate(group.due_dates, practiceId, existing.due_date);
    syncDueState();
  }
  if (!existing?.submission_id) return "free";
  flushDraftSave();
  const { submission_id, is_member, can_accept, late } = existing;
  state.practiceForm = null;
  renderPartTabs(null);
  if (is_member) {
    measurementFields.innerHTML = `
      <div class="edit-banner">
        <div>Ya sos miembro del informe de este subgrupo.</div>
        <button type="button" class="view-existing-btn" data-id="${escapeHtml(submission_id)}">Ver informe</button>
      </div>`;
    measurementFields.querySelector(".view-existing-btn")?.addEventListener("click", (e) => {
      const id = e.currentTarget.dataset.id;
      openSubmissionWorkspace(id).catch(showError);
    });
    return "blocked";
  }
  if (late) {
    measurementFields.innerHTML = `<div class="edit-banner"><div>${escapeHtml(late)}</div></div>`;
    return "blocked";
  }
  if (can_accept) {
    measurementFields.innerHTML = `
      <div class="edit-banner">
        <div>Hay un informe para este subgrupo. Podés aceptar la invitación para ver las medidas.</div>
        <button type="button" class="accept-existing-btn" data-id="${escapeHtml(submission_id)}">Aceptar invitación</button>
      </div>`;
    measurementFields.querySelector(".accept-existing-btn")?.addEventListener("click", async (e) => {
      const id = e.currentTarget.dataset.id;
      const { acceptInvitation } = await import("./invitations.js");
      await acceptInvitation(id);
      await loadSubmissionForm();
    });
    return "blocked";
  }
  measurementFields.innerHTML = `
    <div class="edit-banner">
      <div>Este subgrupo ya tiene un informe. Si corresponde, pedile al docente que te agregue.</div>
    </div>`;
  return "blocked";
}

const SUBMIT_DENIED = "Ya no podés entregar esta práctica en este grupo. Consultá con tu docente.";

function showFormNotice(text, retry) {
  measurementFields.querySelector("[data-form-notice]")?.remove();
  if (!text) return;
  measurementFields.insertAdjacentHTML("afterbegin", `
    <div class="edit-banner" role="alert" data-form-notice>
      <div>${escapeHtml(text)}</div>
      ${retry ? `<button type="button" data-form-retry>Reintentar</button>` : ""}
    </div>`);
  measurementFields.querySelector("[data-form-retry]")?.addEventListener("click", () => retry().then(focusForm).catch(showError));
}

let activePart = null;

export function renderPartTabs(practiceId) {
  if (!practicePartTabs) return;

  const definition = state.practiceForm?.definition;
  const innerParts = definition?.practice_id === practiceId ? definitionParts(definition) : [];
  if (innerParts.length) {
    if (!innerParts.some((p) => p.id === activePart)) activePart = innerParts[0].id;
    practicePartTabs.classList.remove("hidden");
    practicePartTabs.innerHTML = innerParts
      .map(
        (p) =>
          `<button type="button" class="part-tab ${p.id === activePart ? "active" : ""}" data-part-id="${escapeHtml(p.id)}">${escapeHtml(p.label)}</button>`
      )
      .join("");
    practicePartTabs.querySelectorAll(".part-tab").forEach((tab) => {
      tab.addEventListener("click", () => activatePart(tab.dataset.partId));
    });
    return;
  }

  practicePartTabs.classList.add("hidden");
  practicePartTabs.innerHTML = "";
}

const activeDetermination = new Map();
let determinationPractice = null;

function determinationTabsHtml(definition) {
  const scopes = new Map(
    definition.quantities
      .filter((q) => q.per_determination)
      .map((q) => determinationsFor(definition, q.symbol))
      .filter((d) => d?.display === "pestanas")
      .map((d) => [d.scope, d]),
  );
  return [...scopes]
    .map(([scope, d]) => {
      const buttons = Array.from(
        { length: d.count },
        (_, i) => `<button type="button" class="part-tab" data-determination="${i}">${escapeHtml(d.label.trim())} ${i + 1}</button>`,
      ).join("");
      const section = scope ? ` data-section="${escapeHtml(scope)}"` : "";
      return `<div class="practice-part-tabs determination-tabs" data-det-tabs="${escapeHtml(scope)}"${section}>${buttons}</div>`;
    })
    .join("");
}

function applyDeterminationVisibility() {
  measurementFields.querySelectorAll("[data-det-tabs]").forEach((strip) => {
    const scope = strip.dataset.detTabs;
    const count = strip.querySelectorAll(".part-tab").length;
    const active = Math.min(activeDetermination.get(scope) ?? 0, count - 1);
    strip.querySelectorAll(".part-tab").forEach((tab) => {
      tab.classList.toggle("active", Number(tab.dataset.determination) === active);
    });
    measurementFields.querySelectorAll(`[data-det-scope="${cssEscape(scope)}"]`).forEach((el) => {
      el.classList.toggle("det-hidden", Number(el.dataset.determination) !== active);
    });
  });
}

function wireDeterminationTabs() {
  const practice = state.practiceForm?.definition?.practice_id ?? null;
  if (practice !== determinationPractice) {
    activeDetermination.clear();
    determinationPractice = practice;
  }
  measurementFields.querySelectorAll("[data-det-tabs] .part-tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      activeDetermination.set(tab.closest("[data-det-tabs]").dataset.detTabs, Number(tab.dataset.determination));
      applyDeterminationVisibility();
    });
  });
  applyDeterminationVisibility();
}

function revealField(field) {
  const block = field.closest("[data-det-scope]");
  if (block) {
    activeDetermination.set(block.dataset.detScope, Number(block.dataset.determination));
    applyDeterminationVisibility();
  }
  const section = field.closest("[data-section][hidden]")?.dataset.section;
  if (section && practicePartTabs) activatePart(section);
}

function activatePart(id) {
  activePart = id;
  practicePartTabs.querySelectorAll(".part-tab").forEach((t) => t.classList.toggle("active", t.dataset.partId === id));
  applyPartVisibility();
}

function revealEmptyGroup(measurements, metaMap, error) {
  const m = measurements.find((m) => m.operator_replicas && groupError(m, metaMap[m.quantity_id] ?? {}) === error);
  const empty = m?.operator_replicas.findIndex((reps) => reps.length === 0);
  if (empty == null || empty === -1) return;
  const row = measurementFields.querySelector(
    `.operator-quantity[data-quantity-id="${cssEscape(m.quantity_id)}"] [data-operator-index="${empty}"]`,
  );
  if (row) revealField(row);
}

measurementFields.addEventListener(
  "invalid",
  (event) => {
    if (measurementFields.querySelector("input:invalid, select:invalid, textarea:invalid") === event.target) {
      revealField(event.target);
    }
  },
  true,
);

function applyPartVisibility() {
  if (!definitionParts(state.practiceForm?.definition).length) return;
  measurementFields.querySelectorAll("[data-section]").forEach((el) => {
    el.hidden = el.dataset.section !== activePart;
  });
}

function quantityRowRenderer(definition, instruments, draft) {
  const groupOf = (q) => {
    const d = q.per_determination ? determinationsFor(definition, q.symbol) : null;
    return d ? { count: d.count, label: d.label.trim(), scope: d.display === "pestanas" ? d.scope : null } : null;
  };
  const legendHtml = (q) => quantityNameHtml(q);
  const drafted = state.editPrefill
    ? new Set(state.editPrefill.map((m) => m.quantity_id))
    : draftedKeys(draft?.measurements);

  const rendersChrono = (q, opIndex) => {
    const key = opIndex != null ? `${q.id}#${opIndex}` : q.id;
    return q.repeated && q.input_widget === "cronometro" && !state.editingSubmissionId && (!drafted.has(key) || state.chronometers.has(key));
  };

  const measurementRowHtml = (q, opIndex, chrono = rendersChrono(q, opIndex)) => {
    const opAttr = opIndex != null ? ` data-operator-index="${opIndex}"` : "";
    if (isFixedGiven(q)) return fixedGivenHtml(q, legendHtml(q));
    if (q.is_given) {
      const uField = !hasUncertainty(q)
        ? ""
        : `<label>Incertidumbre ${uLabel({ k: q.given_k })}
              <div class="replica-input-wrap">
                <input class="measure-given-u" type="number" step="any" min="0" placeholder="U" />
                ${unitSelectHtml(quantityUnits(q))}
              </div>
            </label>`;
      return `
        <fieldset class="measurement-row measurement-row--given" data-quantity-id="${escapeHtml(q.id)}" data-is-given="1">
          <legend>${legendHtml(q)}</legend>
          <div class="form-grid">
            <label>Valor
              <div class="replica-input-wrap">
                ${givenValueInputHtml(q)}
                ${unitSelectHtml(quantityUnits(q))}
              </div>
            </label>
            ${uField}
          </div>
        </fieldset>
      `;
    }
    if (chrono) {
      return `
        <fieldset class="measurement-row measurement-row--chrono"
                  data-quantity-id="${escapeHtml(q.id)}" data-is-chrono="1"${opAttr}>
          <legend>${legendHtml(q)}</legend>
          ${instrumentSelectorsHtml(instruments, q, true)}
          ${chronoWidgetInnerHtml()}
          <div class="series-debug"></div>
        </fieldset>
      `;
    }
    return `
      <fieldset class="measurement-row" data-quantity-id="${escapeHtml(q.id)}"${opAttr}>
        <legend>${legendHtml(q)}</legend>
        <div class="measure-body${q.repeated ? " measure-body--stacked" : ""}">
          ${instrumentSelectorsHtml(instruments, q)}<div class="measure-sep"></div>
          <div class="measure-right">
            <div class="measure-values" data-repeated="${q.repeated ? "1" : "0"}">
              ${renderReplicaInput(quantityUnits(q), q.default_value)}
            </div>
            ${q.repeated ? `<button type="button" class="add-replica">＋ agregar réplica</button>` : ""}
          </div>
        </div>
      </fieldset>
    `;
  };

  const quantityRowHtml = (q) => {
    const group = groupOf(q);
    if (!group) return measurementRowHtml(q, null);
    const chrono = Array.from({ length: group.count }, (_, i) => !q.is_given && rendersChrono(q, i));
    const givenRow = (i) => `
      <fieldset class="measurement-row" data-quantity-id="${escapeHtml(q.id)}" data-operator-index="${i}">
        <legend>${quantityNameHtml(q)}</legend>
        <div class="measure-values" data-repeated="0">
          <div class="replica">${givenValueInputHtml(q, "measure-value")}${unitSelectHtml(quantityUnits(q))}</div>
        </div>
      </fieldset>`;
    const row = (i) => (q.is_given ? givenRow(i) : measurementRowHtml(q, i, chrono[i]));
    const tab = (i) =>
      group.scope != null ? ` data-det-scope="${escapeHtml(group.scope)}" data-determination="${i}"` : "";
    const blocks = chrono
      .map((_, i) => `<div class="operator-block"${tab(i)}><h5 class="operator-label">${escapeHtml(group.label)} ${i + 1}</h5>${row(i)}</div>`)
      .join("");
    const sharedU = !hasUncertainty(q)
      ? ""
      : `<label>Incertidumbre ${uLabel({ k: q.given_k })}, la misma en todas
          <div class="replica-input-wrap">
            <input class="measure-given-u" type="number" step="any" min="0" placeholder="U" />
            ${unitSelectHtml(quantityUnits(q))}
          </div>
        </label>`;
    const per = group.label.toLowerCase();
    const labelAttr = ` data-group-label="${escapeHtml(group.label)}"`;
    return `
      <div class="operator-quantity" data-quantity-id="${escapeHtml(q.id)}"${labelAttr}>
        <h4 class="measurement-section-title">${quantityNameHtml(q)} <span class="submission-meta">— por ${escapeHtml(per)}</span></h4>
        ${q.is_given ? sharedU : ""}
        ${blocks}
      </div>
    `;
  };
  return quantityRowHtml;
}

export function applyFormResultFormat() {
  setResultFormat(state.draftPreviewPracticeId ? {} : courseResultFormat(courseSelect.value));
}

export function renderMeasurementFields(draft) {
  if (!state.practiceForm) {
    measurementFields.innerHTML = "";
    return;
  }
  const { definition, instruments } = state.practiceForm;
  setDisplaySymbols(definition.display_symbols);
  applyFormResultFormat();
  syncSubmitLock();
  syncDueState();
  if (definition.quantities.length === 0) {
    measurementFields.innerHTML = `<p class="submission-meta">Esta practica todavia no tiene magnitudes definidas.</p>`;
    return;
  }

  if (definition.analysis_kind === "curva" && (definition.curves?.length ?? 0) === 0) {
    measurementFields.innerHTML = `<p class="submission-meta">Esta práctica de curva todavía no tiene curvas definidas. Pedile al docente que las configure antes de entregar.</p>`;
    if (submitButton) setOtherDisabled(submitButton, true);
    return;
  }

  const quantityRowHtml = quantityRowRenderer(definition, instruments, draft);
  if (POINT_KINDS.includes(definition.analysis_kind)) {
    renderSeriesTable(definition, quantityRowHtml);
    measurementFields.insertAdjacentHTML("afterbegin", determinationTabsHtml(definition));
    measurementFields.insertAdjacentHTML("beforeend", seriesFinalResultsHtml(definition));
    wireDeterminationTabs();
    return;
  }

  const sections = definitionSections(definition);
  if (sections) {
    const { grouped, rest } = groupBySections(definition.quantities, sections);
    const allFinals = (definition.results ?? []).filter((r) => r.is_final);
    const embedded = new Set();
    const blocks = grouped.map(({ sec, rows }) => {
      const secFinals = allFinals.filter((r) => !embedded.has(r.symbol) && (sec.results ?? []).includes(r.symbol));
      if (rows.length === 0 && secFinals.length === 0) return "";
      secFinals.forEach((r) => embedded.add(r.symbol));
      const helper = rows.some(needsChronoHelper) ? chronoHelperSectionHtml() : "";
      const secAttr = sec.id ? ` data-section="${escapeHtml(sec.id)}"` : "";
      const finalsHtml = secFinals.length
        ? `<h5 class="measurement-section-subtitle">Resultado final <span class="submission-meta">— opcional</span></h5>
           ${expandDeterminationResults(definition, secFinals).map((r) => finalResultRowHtml(r, sec.id ?? null)).join("")}`
        : "";
      return `<div class="measurement-section"${secAttr}>
          <h4 class="measurement-section-title">${escapeHtml(sec.title)}</h4>
          ${formHelpHtml(sec.help_text)}
          ${rows.map(quantityRowHtml).join("")}
          ${helper}
          ${finalsHtml}
        </div>`;
    });
    const leftoverFinals = allFinals.filter((r) => !embedded.has(r.symbol));
    measurementFields.innerHTML =
      determinationTabsHtml(definition) +
      partHelpHtml(definition) +
      blocks.join("") +
      rest.map(quantityRowHtml).join("") +
      finalsByPartHtml(definition, leftoverFinals);
  } else {
    const helper = definition.quantities.some(needsChronoHelper) ? chronoHelperSectionHtml() : "";
    measurementFields.innerHTML =
      determinationTabsHtml(definition) +
      definition.quantities.map(quantityRowHtml).join("") +
      helper +
      finalResultSectionHtml(definition);
  }
  wireDeterminationTabs();
  wireChronoHelpers();

  wireInstrumentSelectors(measurementFields);

  measurementFields.querySelectorAll(".measurement-row:not([data-final-result])").forEach(wireMeasurementRow);
}

export function wireMeasurementRow(row) {
  if (row.dataset.isChrono === "1") {
    wireChronometerWidget(row, chronoKeyFor(row));
    return;
  }
  if (row.dataset.isGiven === "1") return;
  wireReplicaRow(row);
}

function finalsByPartHtml(definition, finals) {
  const parts = finals.map((r) => finalPart(definition, r));
  const byPart = new Map();
  finals.forEach((r, i) => byPart.set(parts[i], [...(byPart.get(parts[i]) ?? []), r]));
  return [...byPart].map(([part, rows]) => finalResultSectionHtml(definition, rows, part)).join("");
}

function finalPart(definition, r) {
  return partForResult(r.symbol) ?? symbolPart(definition, r.symbol);
}

function partForResult(symbol) {
  const sections = definitionSections(state.practiceForm?.definition) ?? [];
  return sections.find((sec) => sec.id && (sec.results ?? []).includes(symbol))?.id ?? null;
}

export function finalResultRowHtml(r, sectionId) {
  const part =
    sectionId !== undefined
      ? sectionId
      : r.part !== undefined
        ? r.part
        : partForResult(r.symbol) ?? symbolPart(state.practiceForm?.definition, r.symbol);
  const tab = r.determination?.tabs
    ? ` data-det-scope="${escapeHtml(r.determination.scope)}" data-determination="${r.determination.index}"`
    : "";
  const uField = !hasUncertainty(r)
    ? ""
    : `
        <label>Incertidumbre ${uLabel(definitionExpansion(state.practiceForm?.definition, part))}
          <div class="replica-input-wrap">
            <input class="final-result-u" type="number" step="any" min="0" placeholder="U" />
            ${unitSelectHtml(inputUnits(r.base ?? r.symbol, r.unit))}
          </div>
        </label>`;
  return `
    <fieldset class="measurement-row" data-final-result="1" data-symbol="${escapeHtml(r.symbol)}"${part ? ` data-section="${escapeHtml(part)}"` : ""}${tab}>
      <legend>${symbolHtml(r.determination ? r.base : r.symbol)} <span class="submission-meta">${inlineMathHtml(r.name)}${r.unit ? ` (${unitHtml(r.unit)})` : ""}</span></legend>
      <div class="form-grid">
        <label>Valor
          <div class="replica-input-wrap">
            <input class="final-result-value" type="number" step="any" placeholder="valor" />
            ${unitSelectHtml(inputUnits(r.base ?? r.symbol, r.unit))}
          </div>
        </label>${uField}
      </div>
    </fieldset>`;
}

function seriesFinalResultsHtml(definition) {
  const finals = (definition.results ?? []).filter((r) => r.is_final);
  const sections = (definitionSections(definition) ?? []).filter((sec) => !sec.series);
  const shared = new Set(definition.quantities.filter((q) => !q.per_point || q.is_given).map((q) => q.symbol));
  const withRows = sections.filter((sec) => (sec.symbols ?? []).some((sym) => shared.has(sym)));
  const titled = sections
    .filter((sec) => !withRows.includes(sec))
    .map((sec) => ({ sec, rows: finals.filter((r) => (sec.results ?? []).includes(r.symbol)) }))
    .filter(({ rows }) => rows.length);
  const embedded = new Set(
    [...withRows, ...titled.map(({ sec }) => sec)].flatMap((sec) => sec.results ?? []),
  );
  const titledAbove = new Set(columnSections(definition, sections));
  const titledHtml = titled.map(({ sec, rows }) => {
    const secAttr = sec.id ? ` data-section="${escapeHtml(sec.id)}"` : "";
    const heading = titledAbove.has(sec)
      ? `<h5 class="measurement-section-subtitle">Resultado final — ${escapeHtml(sec.title)} <span class="submission-meta">— opcional</span></h5>`
      : `<h4 class="measurement-section-title">${escapeHtml(sec.title)}</h4>
        ${formHelpHtml(sec.help_text)}
        <h5 class="measurement-section-subtitle">Resultado final <span class="submission-meta">— opcional</span></h5>`;
    return `<div class="measurement-section"${secAttr}>
        ${heading}
        ${expandDeterminationResults(definition, rows).map((r) => finalResultRowHtml(r, sec.id ?? null)).join("")}
      </div>`;
  });
  return titledHtml.join("") + finalsByPartHtml(definition, finals.filter((r) => !embedded.has(r.symbol)));
}

function finalResultSectionHtml(definition, finals, part = null) {
  const rows = finals ?? (definition.results ?? []).filter((r) => r.is_final);
  if (!rows.length) return "";
  const partAttr = part ? ` data-section="${escapeHtml(part)}"` : "";
  return `
    <div class="measurement-section final-results-section"${partAttr}>
      <h4 class="measurement-section-title">Resultado final <span class="submission-meta">— opcional</span></h4>
      <p class="submission-meta">Si ya calculaste tu resultado, cargalo acá. Podés dejarlo para más adelante; el docente puede cargarlo después.</p>
      ${expandDeterminationResults(definition, rows).map((r) => finalResultRowHtml(r)).join("")}
    </div>
  `;
}

export function collectFinalResults({ incomplete = false } = {}) {
  const scalar = [...measurementFields.querySelectorAll('[data-final-result="1"]')].reduce((acc, row) => {
    const valInput = row.querySelector(".final-result-value");
    const uInput = row.querySelector(".final-result-u");
    const rawVal = valInput.value.trim();
    const rawU = uInput?.value.trim() ?? "";
    if (rawVal === "" && !(incomplete && rawU !== "")) return acc;
    const value = rawVal === "" ? null : toDeclaredUnit(rawVal, valInput.closest(".replica-input-wrap"));
    if (value != null && !Number.isFinite(value)) return acc;
    const u = rawU === "" ? null : toDeclaredUnit(rawU, uInput.closest(".replica-input-wrap"), { uncertainty: true });
    acc.push({ symbol: row.dataset.symbol, value, u_expanded: u != null && Number.isFinite(u) ? u : null });
    return acc;
  }, []);
  return [...scalar, ...collectSeriesPointResults({ incomplete })];
}

export function wireReplicaRow(row) {
  row.querySelector(".add-replica")?.addEventListener("click", () => {
    const previous = [...row.querySelectorAll(".replica .unit-select")].at(-1);
    row.querySelector(".measure-values").insertAdjacentHTML("beforeend", renderReplicaInput(rowUnits(row)));
    const added = [...row.querySelectorAll(".replica .unit-select")].at(-1);
    if (previous && added) added.selectedIndex = previous.selectedIndex;
    wireRemoveReplica(row);
  });
  wireRemoveReplica(row);
}

function wireRemoveReplica(row) {
  const replicas = row.querySelectorAll(".replica");
  row.querySelectorAll(".remove-replica").forEach((btn) => {
    btn.onclick = () => {
      if (row.querySelectorAll(".replica").length <= 1) return;
      btn.closest(".replica").remove();
      wireRemoveReplica(row);
      row.dispatchEvent(new Event("input", { bubbles: true }));
    };
  });
  if (replicas.length === 1) {
    const only = replicas[0].querySelector(".remove-replica");
    if (only) only.style.visibility = "hidden";
  } else {
    row.querySelectorAll(".remove-replica").forEach((b) => (b.style.visibility = "visible"));
  }
}

export function collectMeasurements({ incomplete = false } = {}) {
  const seriesTable = measurementFields.querySelector(".series-table");
  if (seriesTable) {
    const quantityIds = [...seriesTable.querySelectorAll("th[data-quantity-id]")].map((th) => th.dataset.quantityId);
    const replicaIds = new Set(
      [...seriesTable.querySelectorAll(".series-replica")].map((i) => i.dataset.quantityId),
    );
    const singleValues = new Map(quantityIds.map((id) => [id, []]));
    const replicaPoints = new Map([...replicaIds].map((id) => [id, []]));
    seriesTable.querySelectorAll(".series-row").forEach((row) => {
      const cells = [...row.querySelectorAll(".series-cell")];
      const parsed = cells.map((cell) => {
        const replicaInput = cell.querySelector(".series-replica");
        if (replicaInput) {
          const reps = cellReplicaValues(cell, { incomplete });
          return {
            id: replicaInput.dataset.quantityId,
            replicas: reps,
            ok: reps.length > 0 && reps.every(Number.isFinite),
          };
        }
        const input = cell.querySelector(".series-value");
        const raw = input.value.trim();
        const v = raw === "" ? NaN : toDeclaredUnit(raw, cell);
        return { id: input.dataset.quantityId, value: v, ok: Number.isFinite(v) };
      });
      if (!incomplete && parsed.some((p) => !p.ok)) return;
      parsed.forEach((p) => {
        if (p.replicas) replicaPoints.get(p.id).push(p.replicas);
        else singleValues.get(p.id).push(p.value);
      });
    });
    const series = quantityIds.map((id) =>
      replicaIds.has(id)
        ? { quantity_id: id, instrument_id: null, scale_id: null, values: [], given_u: null, point_replicas: replicaPoints.get(id) }
        : { quantity_id: id, instrument_id: null, scale_id: null, values: singleValues.get(id), given_u: null },
    );
    return [...series, ...collectGroupsAndStandalone({ incomplete })];
  }
  return collectGroupsAndStandalone({ incomplete });
}

const defaultValues = () => new Map(state.practiceForm.definition.quantities.map((q) => [q.id, q.default_value ?? null]));

export function collectDraftMeasurements(options) {
  const defaults = defaultValues();
  return collectMeasurements(options).map((m) => ({ ...m, default_value: defaults.get(m.quantity_id) }));
}

function collectGroupsAndStandalone({ incomplete }) {
  const out = [...measurementFields.querySelectorAll(".operator-quantity")].map((container) => {
    const rows = [...container.querySelectorAll(".measurement-row")].sort(
      (a, b) => Number(a.dataset.operatorIndex) - Number(b.dataset.operatorIndex)
    );
    const own = rows.map((row) => row.querySelector(".measure-selectors"));
    return {
      quantity_id: container.dataset.quantityId,
      instrument_id: null,
      scale_id: null,
      values: [],
      given_u: sharedGivenU(container),
      operator_replicas: rows.map(rowSeriesValues),
      operator_instruments: own.every(Boolean) ? own.map((el, i) => ({ ...selectedInstrument(el), ...rowAppreciation(rows[i]), ...(incomplete && pickerNotes(rows[i])) })) : null,
    };
  });

  const standalone = [...measurementFields.querySelectorAll(".measurement-row:not([data-final-result])")].filter(
    (row) => !row.closest(".operator-quantity")
  );
  for (const row of standalone) {
    out.push({ ...collectStandaloneRow(row), ...(incomplete && pickerNotes(row)) });
  }
  return out;
}

function selectedInstrument(selectors) {
  return {
    instrument_id: selectors.querySelector(".measure-instrument").value || null,
    scale_id: selectors.querySelector(".measure-scale").value || null,
  };
}

function pickerNotes(row) {
  const retired = row.querySelector("[data-retired]")?.dataset.retired;
  const lost = row.querySelector("[data-lost-appreciation]")?.dataset.lostAppreciation;
  return { ...(retired && { retired: JSON.parse(retired) }), ...(lost && { lost_appreciation: JSON.parse(lost) }) };
}

function sharedGivenU(container) {
  const input = container.querySelector(".measure-given-u");
  const raw = input?.value.trim() ?? "";
  if (raw === "") return null;
  const u = toDeclaredUnit(raw, input.closest(".replica-input-wrap"), { uncertainty: true });
  return Number.isFinite(u) ? u : null;
}

function collectStandaloneRow(row) {
  if (row.dataset.fixedValue != null) {
    const { quantityId, fixedValue, fixedU } = row.dataset;
    return { quantity_id: quantityId, instrument_id: null, scale_id: null, values: [Number(fixedValue)], given_u: fixedU === "" ? null : Number(fixedU) };
  }
  if (row.dataset.isGiven === "1") {
    const valInput = row.querySelector(".measure-given-value");
    const uInput = row.querySelector(".measure-given-u");
    const rawVal = valInput.value.trim();
    const rawU = uInput?.value.trim() ?? "";
    const value = rawVal === "" ? null : toDeclaredUnit(rawVal, valInput.closest(".replica-input-wrap"));
    const given_u = rawU === "" ? null : toDeclaredUnit(rawU, uInput.closest(".replica-input-wrap"), { uncertainty: true });
    return {
      quantity_id: row.dataset.quantityId,
      instrument_id: null,
      scale_id: null,
      values: value != null && Number.isFinite(value) ? [value] : [],
      given_u: given_u != null && Number.isFinite(given_u) ? given_u : null,
    };
  }
  return {
    quantity_id: row.dataset.quantityId,
    instrument_id: row.querySelector(".measure-instrument")?.value || null,
    scale_id: row.querySelector(".measure-scale")?.value || null,
    ...rowAppreciation(row),
    values: rowSeriesValues(row),
    given_u: null,
  };
}

function rowAppreciation(row) {
  const selectors = row.querySelector(".measure-selectors");
  const input = selectors?.querySelector(".measure-appreciation");
  const scale = input ? selectedScale(selectors) : null;
  const appreciation = input ? appreciationPayload(scale, input.value) : null;
  return { appreciation, appreciation_unit: appreciation == null ? null : scale.unit };
}

function checkAppreciations() {
  for (const input of measurementFields.querySelectorAll(".measure-appreciation")) {
    const hasReadings = rowSeriesValues(input.closest(".measurement-row")).length > 0;
    input.setCustomValidity(appreciationValidity(input.value, hasReadings));
  }
}

function chronoValues(row) {
  const mode = row.querySelector(".chrono-mode")?.value ?? "consecutivo";
  const readings = state.chronometers.get(chronoKeyFor(row))?.readings(mode) ?? [];
  const q = state.practiceForm.definition.quantities.find((quantity) => quantity.id === row.dataset.quantityId);
  const seconds = quantityUnits(q).find((u) => unitKey(u.label) === "s");
  return seconds ? readings.map((v) => toDeclared(v, seconds)) : readings;
}

function rowSeriesValues(row) {
  if (row.dataset.isChrono === "1") {
    const all = chronoValues(row);
    const dbg = state.seriesDebug.get(chronoKeyFor(row));
    return dbg ? all.filter((_, i) => !dbg.discarded.has(i)) : all;
  }
  return [...row.querySelectorAll(".replica")].reduce((acc, replica) => {
    const raw = replica.querySelector(".measure-value").value.trim();
    if (raw === "") return acc;
    const n = toDeclaredUnit(raw, replica);
    if (Number.isFinite(n)) acc.push(n);
    return acc;
  }, []);
}

function collectMeta() {
  const meta = {};
  measurementFields.querySelectorAll('.measurement-row[data-is-chrono="1"]').forEach((row) => {
    const key = chronoKeyFor(row);
    const dbg = state.seriesDebug.get(key);
    if (!dbg) return;
    const all = chronoValues(row);
    const discarded = [...dbg.discarded].filter((i) => i < all.length).map((i) => all[i]);
    if (discarded.length > 0 || (dbg.bins && dbg.bins > 0)) {
      meta[key] = { bins: dbg.bins || null, discarded };
    }
  });
  return Object.keys(meta).length ? meta : null;
}

function buildMetaMap(measurements) {
  const map = {};
  const quantities = state.practiceForm?.definition?.quantities ?? [];
  for (const m of measurements) {
    const def = quantities.find((q) => q.id === m.quantity_id);
    const row = measurementFields.querySelector(
      `.measurement-row[data-quantity-id="${CSS.escape(m.quantity_id)}"]`
    );
    const group = measurementFields.querySelector(
      `.operator-quantity[data-quantity-id="${CSS.escape(m.quantity_id)}"]`
    );
    map[m.quantity_id] = {
      groupLabel: group?.dataset.groupLabel ?? null,
      name: def?.name ?? row?.querySelector("legend")?.textContent?.trim() ?? m.quantity_id,
      isGiven: def?.is_given ?? row?.dataset.isGiven === "1",
      isChrono: row?.dataset.isChrono === "1",
      perPoint: def?.per_point ?? true,
      hasUncertainty: hasUncertainty(def),
      optional: def?.optional ?? false,
    };
  }
  return map;
}

export async function submitFormSubmission() {
  const key = submissionKey();
  if (!practiceSelect.value || inFlight.has(key)) return;
  if (!state.practiceForm) {
    submitStatus.textContent = "No hay un formulario cargado.";
    return;
  }
  if (state.draftPreviewPracticeId) latestResult.classList.add("hidden");

  const measurements = collectMeasurements();
  const definition = state.practiceForm?.definition;
  const analysisKind = definition?.analysis_kind ?? "";
  const metaMap = buildMetaMap(measurements);
  const validationError = validateMeasurements(measurements, analysisKind, metaMap);
  if (validationError) {
    submitStatus.textContent = validationError;
    revealEmptyGroup(measurements, metaMap, validationError);
    return;
  }

  if (state.draftPreviewPracticeId) {
    await calculateDraftPreview(measurements);
    return;
  }

  inFlight.add(key);
  syncSubmitLock();
  const { side } = state;
  const editingId = state.editingSubmissionId;
  const practiceId = practiceSelect.value;
  const groupId = groupSelect.value;
  const sameForm = () => practiceSelect.value === practiceId && (editingId || groupSelect.value === groupId);
  const onScreen = () => sameForm() && state.editingSubmissionId === editingId;
  const sending = sendingText();
  submitStatus.textContent = sending;
  try {
    if (editingId) {
      await postJson(`/api/submissions/${editingId}/edit`, {
        measurements,
        student_results: collectFinalResults(),
        student_comment: studentComment?.value.trim() || null,
      });
      showToast("Cambios guardados", "success");
      if (onScreen()) submitStatus.textContent = "Cambios guardados";
      await afterSaving(loadSubmissions());
      if (!onScreen()) return;
      exitEditMode();
      openSubmissionWorkspace(editingId, side).catch(showError);
      return;
    }
    saveDraft();
    const submittedDraftKey = draftKey();
    const payload = {
      course_id: courseSelect.value,
      group_id: groupId,
      practice_id: practiceId,
      measurements,
      meta: collectMeta(),
      student_results: collectFinalResults(),
      student_comment: studentComment?.value.trim() || null,
      practice_version: formPracticeVersion(practiceId),
    };
    if (subgroupSelect.value && !subgroupSelect.disabled) {
      const course = selectedCourse();
      const previous = selectedSubgroupAssignment();
      const assignment = await postJson(`/api/academic/groups/${groupId}/practice-subgroup`, {
        practice_id: practiceId,
        subgroup_number: Number(subgroupSelect.value),
      });
      if (course && assignment) {
        course.subgroup_assignments = (course.subgroup_assignments ?? []).filter((a) => a !== previous).concat(assignment);
      }
    }
    const submission = await postJson("/api/submissions/form", payload);
    if (onScreen()) submitStatus.textContent = "Entrega guardada";
    showToast("Entrega guardada", "success");
    clearDraft(submittedDraftKey);
    if (onScreen()) measurementFields.querySelectorAll("[data-note]").forEach((note) => note.remove());
    const { renderAnalysis } = await import("./analysis.js");
    if (onScreen()) {
      renderAnalysis(latestResult, submission, false, null, definition);
      latestResult.classList.remove("hidden");
    }
    await afterSaving(loadSubmissions());
  } catch (error) {
    if (!editingId) error.message = lateDraftMessage(error.message);
    if (onScreen()) submitStatus.textContent = error.message;
    showError(error);
  } finally {
    inFlight.delete(key);
    if (sameForm()) {
      syncSubmitLock();
      if (submitStatus.textContent === sending && !inFlight.has(submissionKey())) submitStatus.textContent = "";
    }
    syncDueState();
    if (!editingId && state.user?.takes) await refreshOwnSubgroups();
  }
}

function pickedSubgroup() {
  return subgroupSelect.disabled || !changedFromRender(subgroupSelect) ? "" : subgroupSelect.value;
}

function redrawSubgroups(picked) {
  updateSubgroupSelector();
  if (!subgroupSelect.disabled && [...subgroupSelect.options].some((o) => o.value && o.value === picked)) subgroupSelect.value = picked;
}

export async function refreshOwnSubgroups() {
  const [academic, me] = await Promise.all([
    state.user?.takes ? fetchList("/api/academic/context", "take").catch(() => null) : null,
    fetchJson("/api/auth/me").catch(() => null),
  ]);
  if (me) {
    const { replaceUser } = await import("./navigation.js");
    await replaceUser(me.user);
  }
  for (const fresh of academic?.courses ?? []) {
    const course = sideData("take").academic?.courses.find((item) => item.id === fresh.id);
    if (!course) continue;
    course.subgroup_assignments = fresh.subgroup_assignments;
    for (const group of fresh.groups) {
      const current = course.groups.find((item) => item.id === group.id);
      if (current) current.member_subgroups = group.member_subgroups;
    }
  }
  if (state.side === "take") redrawSubgroups(pickedSubgroup());
}

let draftPreviewRequest = 0;

async function calculateDraftPreview(measurements) {
  const request = ++draftPreviewRequest;
  if (submitButton) setOtherDisabled(submitButton, true);
  submitStatus.textContent = "Calculando...";
  try {
    const analysis = await postJson(
      `/api/practices/${encodeURIComponent(state.draftPreviewPracticeId)}/analyze-preview`,
      { measurements, draft: true },
    );
    const { formAnalysisMarkup } = await import("./analysis.js");
    if (request !== draftPreviewRequest) return;
    setDisplaySymbols(state.practiceForm?.definition?.display_symbols);
    applyFormResultFormat();
    latestResult.innerHTML = formAnalysisMarkup(analysis, comparisonPairs(state.practiceForm?.definition));
    latestResult.classList.remove("hidden");
    submitStatus.textContent = "Calculado con el borrador: no se guardó nada.";
  } catch (error) {
    if (request === draftPreviewRequest) submitStatus.textContent = error.message;
  } finally {
    if (submitButton && request === draftPreviewRequest) setOtherDisabled(submitButton, false);
  }
}

function changedFromRender(el) {
  if (el.tagName === "SELECT") return el.selectedIndex !== Math.max([...el.options].findIndex((o) => o.defaultSelected), 0);
  if (el.type === "checkbox" || el.type === "radio") return el.checked !== el.defaultChecked;
  return el.validity.badInput || el.value.trim() !== el.defaultValue.trim();
}

function hasTypedReadings() {
  return (
    [...state.chronometers.values()].some((c) => c.count > 0) ||
    [...measurementFields.querySelectorAll("input:not(.measure-appreciation), select:not(.measure-instrument):not(.measure-scale)")].some(changedFromRender)
  );
}

function fillExampleData() {
  if (!state.practiceForm) return;
  const { definition, instruments } = state.practiceForm;
  if (hasTypedReadings() && !window.confirm("¿Reemplazar los valores cargados por datos de ejemplo?")) return;
  const chosen = new Map();
  for (const select of measurementFields.querySelectorAll(".measure-instrument")) {
    if (!select.value && !changedFromRender(select)) continue;
    const instrument = instruments.find((i) => i.id === select.value);
    const selectors = select.closest(".measure-selectors");
    const scale = selectors.querySelector(".measure-scale").value;
    const choice = {
      instrument_id: instrument?.id ?? null,
      scale_id: instrument ? scale || instrument.scales?.[0]?.id || null : null,
    };
    const typed = selectors.querySelector(".measure-appreciation")?.value;
    if (typed && choice.scale_id === scale) {
      choice.appreciation = Number(typed);
      choice.appreciation_unit = selectedScale(selectors).unit;
    }
    const id = select.closest("[data-quantity-id]").dataset.quantityId;
    const op = select.closest(".operator-quantity [data-operator-index]")?.dataset.operatorIndex;
    if (op == null) {
      chosen.set(id, { ...chosen.get(id), ...choice });
    } else {
      const c = chosen.get(id) ?? {};
      (c.operator_instruments ??= [])[Number(op)] = choice;
      chosen.set(id, c);
    }
  }
  const measurements = exampleMeasurements(definition, { instruments }).map((m) => {
    const c = chosen.get(m.quantity_id);
    const ops = c?.operator_instruments;
    if (!ops) return { ...m, ...c };
    const fallback = { instrument_id: m.instrument_id, scale_id: m.scale_id };
    const length = m.operator_replicas?.length ?? 0;
    return { ...m, ...c, operator_instruments: Array.from({ length }, (_, i) => ops[i] ?? fallback) };
  });
  const draft = { measurements, finalResults: [] };
  draftPreviewRequest++;
  latestResult.classList.add("hidden");
  submitStatus.textContent = "";
  for (const chrono of state.chronometers.values()) if (chrono.state === "running") chrono.stop();
  restoreChronoDraft(null, previewChronoKey(state.draftPreviewPracticeId));
  renderMeasurementFields(draft);
  applyDraftPrefill(draft);
  applyPartVisibility();
}

function selectDraftPreviewPractice() {
  const option = document.createElement("option");
  option.value = state.draftPreviewPracticeId;
  practiceSelect.replaceChildren(option);
}

function showDraftPreviewChrome(active) {
  for (const field of [groupSelect, subgroupSelect, studentComment]) {
    field?.closest("label")?.classList.toggle("hidden", active);
  }
  document.querySelector("#submission-form").noValidate = active;
  document.querySelector("#draft-preview-banner").classList.toggle("hidden", !active);
}

export async function openDraftPreview(practiceId) {
  if (!canLeaveBoard(null)) return;
  state.draftPreviewPracticeId = practiceId;
  const course = openCourses(state.academic).find((c) => c.practices.some((p) => p.id === practiceId));
  if (course) courseSelect.value = course.id;
  selectDraftPreviewPractice();
  showDraftPreviewChrome(true);
  const banner = document.querySelector("#draft-preview-banner");
  banner.innerHTML = `
    <div>Estás probando el borrador. No se crea ninguna versión ni se guarda ninguna entrega. Los resultados finales que cargues acá no se comparan.</div>
    <button type="button" id="draft-preview-fill" disabled>Rellenar con datos de ejemplo</button>
    <button type="button" id="draft-preview-back">Volver al editor</button>`;
  banner.querySelector("#draft-preview-fill").addEventListener("click", fillExampleData);
  banner.querySelector("#draft-preview-back").addEventListener("click", async () => {
    exitEditMode();
    const { selectView } = await import("./navigation.js");
    selectView("practices");
  });
  const { selectView } = await import("./navigation.js");
  selectView("practica");
  await loadSubmissionForm();
}

function knownCourseId(courseId) {
  return state.academic?.courses.some((c) => c.id === courseId) ? courseId : null;
}

const ACCESS_UNKNOWN = "No se pudo comprobar si seguís teniendo el curso y la práctica. Probá de nuevo.";

async function refreshAccess(submission) {
  if (state.side !== "take") return { left: true };
  const fresh = await fetchList("/api/academic/context", state.side).catch(() => null);
  if (state.side !== "take") return { left: true };
  if (fresh) {
    state.academic = fresh;
    const { renderPracticeNav, highlightPracticeNav } = await import("./navigation.js");
    renderPracticeNav();
    if (document.querySelector("#practica-view").classList.contains("active")) highlightPracticeNav();
  }
  const course = state.academic?.courses.find((c) => c.id === submission.course_id);
  const available = !submission.course_id || Boolean(course?.practices.some((p) => p.id === submission.practice_id));
  return { refreshed: Boolean(fresh), available };
}

function showBannerError(banner, error) {
  const status = banner?.querySelector(".edit-banner-status");
  if (status) status.textContent = error.message;
  showError(error);
}

export async function startEditSubmission(submission, banner) {
  const { refreshed, available, left } = await refreshAccess(submission);
  if (left || !banner.isConnected || banner.getClientRects().length === 0) return;
  if (!available) {
    showBannerError(banner, new Error(refreshed
      ? "No podés editar esta entrega porque ya no tenés disponible el curso o la práctica. Consultá con tu docente."
      : ACCESS_UNKNOWN));
    return;
  }
  state.editingSubmissionId = submission.id;
  state.editingPracticeId = submission.practice_id;
  state.editingGroupId = submission.group_id ?? null;
  state.editingLate = submission.late ?? null;
  state.prefillCourseId = knownCourseId(submission.course_id);
  state.editPrefill = submission.measurements ?? [];
  state.editPrefillStudentResults = submission.student_results ?? [];
  state.editPrefillComment = submission.student_comment ?? "";
  const { selectPracticeFromNav } = await import("./navigation.js");
  await selectPracticeFromNav(submission.practice_id, submission.course_id);
}

export function exitEditMode() {
  draftPreviewRequest++;
  unloadedPreview = null;
  if (state.draftPreviewPracticeId) {
    showDraftPreviewChrome(false);
    restoreChronoDraft(null);
    measurementFields.innerHTML = "";
    latestFormRequest++;
    state.practiceForm = null;
    setFormLoading(false);
  }
  state.draftPreviewPracticeId = null;
  state.editingSubmissionId = null;
  state.editingPracticeId = null;
  state.editingGroupId = null;
  state.editingLate = null;
  state.prefillCourseId = null;
  state.editPrefillComment = null;
  state.editPrefill = null;
  state.editPrefillStudentResults = null;
}

function cancelledDraftTarget(submission) {
  const course_id = submission.course_id ?? courseSelect.value;
  const course = state.academic?.courses.find((c) => c.id === course_id);
  const groups = course?.groups ?? [];
  const wanted = [submission.group_id, state.user?.default_group_id, ...groups.map((g) => g.id)];
  const isMember = (id) => groups.some((g) => g.id === id && g.members.some((m) => m.id === state.user?.id));
  const group_id =
    wanted.find(isMember) ??
    wanted.find((id) => groups.some((g) => g.id === id)) ??
    (course ? "" : submission.group_id ?? "");
  return { course_id, group_id, practice_id: submission.practice_id };
}

export async function cancelSubmission(submission, banner) {
  const fail = (error) => showBannerError(banner, error);
  const url = `/api/submissions/${encodeURIComponent(submission.id)}`;
  let shown;
  let definition;
  try {
    const [files, own] = await Promise.all([fetchJson(`${url}/files`), fetchJson(`${url}/definition`)]);
    shown = files.map((f) => f.id);
    definition = own;
  } catch (error) {
    fail(error);
    return;
  }
  const { refreshed, available, left } = await refreshAccess(submission);
  if (left) return;
  if (!available) {
    fail(new Error(refreshed
      ? "No podés cancelar esta entrega porque ya no tenés disponible el curso o la práctica, y perderías de vista tus datos. Consultá con tu docente."
      : ACCESS_UNKNOWN));
    return;
  }
  const target = cancelledDraftTarget(submission);
  flushDraftSave();
  const draftWarning = loadDraft(draftKey(target))
    ? " Ya tenés un borrador guardado de esta práctica: se va a reemplazar por los valores de esta entrega."
    : "";
  const attachments = shown.length;
  const filesWarning = attachments
    ? ` Se borran también ${attachments === 1 ? "el adjunto" : `los ${attachments} adjuntos`} de la entrega ` +
      "(incluidos los que subieron otros integrantes) y no se pueden recuperar."
    : "";
  const confirmed = window.confirm(
    "¿Cancelar esta entrega? Se va a borrar del servidor; tus valores quedan cargados en el " +
      `formulario para que sigas editando.${filesWarning}${draftWarning} Esta acción no se puede deshacer.`,
  );
  if (!confirmed) return;

  try {
    await deleteJson(`/api/submissions/${submission.id}?attachments=${encodeURIComponent(shown.join(","))}`);
  } catch (error) {
    fail(error);
    return;
  }

  const refreshSubgroups = async () => {
    await refreshOwnSubgroups();
    const sameForm = groupSelect.value === submission.group_id && practiceSelect.value === submission.practice_id;
    if (sameForm && submission.subgroup_number != null && !subgroupSelect.disabled && !subgroupSelect.value) {
      subgroupSelect.value = String(submission.subgroup_number);
    }
  };
  const onScreen = [...document.querySelectorAll(".edit-banner")].some((el) => el.dataset.submissionId === submission.id && el.getClientRects().length);
  if (state.side !== "take" || !onScreen) {
    clearDraft(draftKey(target));
    storeDraft(draftKey(target), submissionDraft(submission, definition));
    showToast("Entrega cancelada: tus valores quedaron en el borrador de la práctica.", "success");
    const sameForm = viewActive("practica") && state.side === "take" && !state.editingSubmissionId && draftKey({ group_id: groupSelect.value }) === draftKey(target);
    await (sameForm ? loadSubmissionForm(refreshSubgroups) : refreshOwnSubgroups());
    await loadSubmissions();
    return;
  }
  exitEditMode();
  const { selectView, highlightPracticeNav } = await import("./navigation.js");
  selectView("practica");
  selectCourse(target.course_id);
  groupSelect.value = target.group_id;
  clearDraft(draftKey(target));
  storeDraft(draftKey(target), submissionDraft(submission, definition));
  practiceSelect.value = target.practice_id;
  highlightPracticeNav();
  latestResult.classList.add("hidden");
  submitStatus.textContent = "";
  practicaTitle.textContent = selectedCourse()?.practices.find((p) => p.id === target.practice_id)?.name ?? "Nueva entrega";
  submitButton.textContent = "Entregar";
  syncDueState();
  updateSubgroupSelector();
  await loadSubmissionForm(refreshSubgroups);
  await loadSubmissions();
}

function submissionDraft(submission, definition) {
  return {
    measurements: submissionMeasurements(submission.measurements),
    finalResults: submission.student_results ?? [],
    comment: submission.student_comment ?? "",
    fromSubmission: true,
    inputUnits: definitionUnits(definition),
  };
}

function applyFinalResultsPrefillFrom(results) {
  const saved = new Map((results ?? []).map((s) => [s.symbol, s]));
  const units = definitionUnits(state.practiceForm.definition);
  measurementFields.querySelectorAll('[data-final-result="1"]').forEach((row) => {
    const { symbol } = row.dataset;
    const s = saved.get(symbol);
    const written = { values: s?.value == null ? [] : [s.value], u: s?.u_expanded ?? null, lost: s?.lost };
    showUnitNote(row.querySelector(".form-grid"), symbol, written, units[symbol], ".final-result-value, .final-result-u");
    if (!s || s.lost) return;
    row.querySelector(".final-result-value").value = s.value;
    const uInput = row.querySelector(".final-result-u");
    if (uInput && s.u_expanded != null) uInput.value = s.u_expanded;
  });
  measurementFields.querySelectorAll(".series-row").forEach((row, k) => {
    row.querySelectorAll(".series-point-result").forEach((input) => {
      const s = saved.get(`${input.dataset.symbol}#${k}`);
      if (s && !s.lost) input.value = s.value;
    });
  });
  showColumnNotes(saved, units);
}

function showColumnNotes(saved, units) {
  const table = measurementFields.querySelector(".series-table");
  if (!table) return;
  const { quantities, point_results = [] } = state.practiceForm.definition;
  const columns = [...table.querySelectorAll("th[data-quantity-id]")].map((th) => {
    const q = quantities.find((quantity) => quantity.id === th.dataset.quantityId);
    const e = restored.byQ.get(q.id);
    const written = { values: e?.pointGroups.flat().filter((v) => v != null) ?? [], u: null, lost: e?.lost };
    return { id: q.id, name: q.name, written, input: `input[data-quantity-id="${cssEscape(q.id)}"]` };
  });
  for (const { symbol, name } of point_results) {
    const own = [...saved.values()].filter((s) => s.symbol.startsWith(`${symbol}#`));
    const written = { values: own.map((s) => s.value), u: null, lost: own[0]?.lost };
    columns.push({ id: symbol, name: name || symbol, written, input: `[data-symbol="${cssEscape(symbol)}"]` });
  }
  const text = document.createElement("span");
  for (const { id, name, written, input } of columns.reverse()) {
    text.innerHTML = inlineMathHtml(name);
    showUnitNote(table.closest(".data-table-wrap"), id, written, units[id], input, text.textContent);
  }
}

export function applyPrefill() {
  if (!state.editingSubmissionId) return;
  applyMeasurementPrefill(
    prefillByQuantity(state.editPrefill),
    state.editPrefillStudentResults,
    state.editPrefillComment,
    true,
  );
}

function applicableDraft() {
  if (state.draftPreviewPracticeId || state.editingSubmissionId) return null;
  return loadDraft();
}

function applyDraftPrefill(draft) {
  if (!draft) return;
  applyMeasurementPrefill(
    draftMeasurementsByQuantity(draft.measurements),
    draft.finalResults,
    draft.comment,
    draft.fromSubmission,
    draft,
  );
}

let restored = {};

function applyMeasurementPrefill(byQ, finalResults, comment, fromSubmission = false, draft = null) {
  restored = { byQ, notes: draft?.notes ?? [], writtenUnits: draft?.writtenUnits ?? {} };
  if (studentComment) studentComment.value = comment ?? "";
  const quantities = new Map(state.practiceForm.definition.quantities.map((q) => [q.id, q]));
  measurementFields.querySelectorAll(".measure-value, .measure-given-value").forEach((input) => {
    const id = input.closest("[data-quantity-id]").dataset.quantityId;
    if (fromSubmission || sameDefault(byQ.get(id), quantities.get(id))) input.value = "";
  });

  const seriesTable = measurementFields.querySelector(".series-table");
  if (seriesTable) {
    const qids = [...seriesTable.querySelectorAll("th[data-quantity-id]")].map((th) => th.dataset.quantityId);
    const nPoints = Math.max(...qids.map((id) => byQ.get(id)?.pointGroups.length ?? 0), 0);
    const cols = state.practiceForm.definition.quantities.filter((q) => q.per_point && !q.is_given);
    const tbody = seriesTable.querySelector("tbody");
    tbody.innerHTML = Array.from({ length: Math.max(nPoints, SERIES_INITIAL_ROWS) }, () => seriesRowHtml(cols)).join("");
    wireSeriesRemove();
    [...tbody.querySelectorAll(".series-row")].forEach((row, i) => {
      row.querySelectorAll(".series-value").forEach((input) => {
        const e = byQ.get(input.dataset.quantityId);
        const v = e?.pointGroups[i]?.[0];
        if (v != null && !e.lost) input.value = v;
      });
      row.querySelectorAll(".series-cell--replicas").forEach((cell) => {
        const id = cell.querySelector(".series-replica")?.dataset.quantityId;
        const reps = byQ.get(id)?.pointGroups[i] ?? [];
        const group = cell.querySelector(".series-replica-group");
        let inputs = [...cell.querySelectorAll(".series-replica")];
        while (group && inputs.length < reps.length) {
          group.insertAdjacentHTML("beforeend", replicaInputHtml(id, inputs.length));
          inputs = [...cell.querySelectorAll(".series-replica")];
        }
        inputs.forEach((input, k) => {
          if (reps[k] != null && !byQ.get(id).lost) input.value = reps[k];
        });
      });
    });
    measurementFields
      .querySelectorAll(".shared-quantities .measurement-row:not([data-final-result])")
      .forEach((row) => {
        if (!row.closest(".operator-quantity")) prefillStandaloneRow(row, byQ);
      });
    prefillGroups(byQ);
    applyFinalResultsPrefillFrom(finalResults);
    refreshSeries();
    return;
  }

  prefillGroups(byQ);
  const standalone = [...measurementFields.querySelectorAll(".measurement-row:not([data-final-result])")].filter(
    (row) => !row.closest(".operator-quantity")
  );
  for (const row of standalone) {
    prefillStandaloneRow(row, byQ);
  }
  applyFinalResultsPrefillFrom(finalResults);
}

function prefillGroups(byQ) {
  measurementFields.querySelectorAll(".operator-quantity").forEach((groupEl) => {
    const e = byQ.get(groupEl.dataset.quantityId);
    if (!e) return;
    const u = groupEl.querySelector(".measure-given-u");
    if (u) {
      u.value = e.lost ? "" : e.value_u ?? "";
      const written = { values: [], u: e.value_u, lost: e.lost };
      showUnitNote(u.closest("label"), groupEl.dataset.quantityId, written, rowUnits(u), ".measure-given-u");
    }
    const blocks = [...groupEl.querySelectorAll(".measurement-row")].sort(
      (a, b) => Number(a.dataset.operatorIndex) - Number(b.dataset.operatorIndex)
    );
    blocks.forEach((row, i) => {
      const own = row.querySelector(".measure-selectors");
      const choice = e.operatorInstruments?.length ? e.operatorInstruments[i] : e;
      prefillReadings(row, e, e.operatorGroups[i] ?? [], choice);
      if (own && choice) fillInstrument(own, choice);
    });
  });
}

function prefillStandaloneRow(row, byQ) {
  const e = byQ.get(row.dataset.quantityId);
  if (!e) return;
  if (row.dataset.isGiven === "1") {
    const u = row.querySelector(".measure-given-u");
    prefillReadings(row, e, e.values, null, e.value_u);
    if (u) u.value = e.lost ? "" : e.value_u ?? "";
    return;
  }
  fillInstrument(row, e);
  prefillReadings(row, e, e.values, e);
}

function sameDefault(e, q) {
  if (!e) return false;
  const { default_value: old, units } = e.before ?? { default_value: e.default_value, units: quantityUnits(q) };
  const current = q.default_value ?? null;
  return old === current || sameValue(old, units, current, quantityUnits(q));
}

const pendingNotes = (place, kind) => restored.notes.filter((note) => note.place === place && note.kind === kind);

const VALUE_INPUTS = ".measure-value, .measure-given-value";
const U_INPUTS = ".measure-given-u, .final-result-u";

function prefillReadings(row, e, readings, choice, u = null) {
  const { quantityId, operatorIndex, isChrono, fixedValue } = row.dataset;
  const q = state.practiceForm.definition.quantities.find((quantity) => quantity.id === quantityId);
  const place = operatorIndex == null ? quantityId : `${quantityId}#${operatorIndex}`;
  const units = quantityUnits(q);
  const current = q.default_value ?? null;
  const old = e.default_value ?? null;
  const [pending] = pendingNotes(place, "default");
  const ownInstrument = !q.is_given && (choice?.instrument_id || choice?.retired?.instrument_id);
  const untouched =
    old == null
      ? pending != null && readings.length === 0
      : !ownInstrument && readings.length === 1 && nearly(readings[0], old);
  const input = row.querySelector(VALUE_INPUTS);
  if (untouched && input) {
    input.value = input.defaultValue;
    input.dataset.keptDefault = "";
  } else if (e.lost) {
    if (input && readings.length) input.value = "";
  } else if (row.dataset.isGiven === "1") {
    if (input && readings[0] != null) input.value = readings[0];
  } else {
    fillReplicaRow(row, readings);
  }
  if (input?.value && !readings.length) input.dataset.keptDefault = "";
  const field = row.querySelector(".measure-values, .form-grid, .fixed-given, .chrono-widget");
  const first = pending ?? { value: e.before?.default_value ?? old, units: e.before?.units ?? units };
  if (untouched && field && !sameValue(first.value, first.units, current, units)) {
    const unit = unitText(first.units[0].label);
    const before = `${exactNumber(first.value)}${unit ? ` ${unit}` : ""}`;
    const note = `Tu docente ${current == null ? "quitó" : "cambió"} este valor: antes era ${before}.`;
    showStudentNote(field, note, VALUE_INPUTS, { place, kind: "default", value: first.value, units: first.units });
  }
  if (fixedValue != null) return;
  const written = { values: untouched ? [] : readings, u, lost: isChrono === "1" ? null : e.lost };
  showUnitNote(field, place, written, units, `${VALUE_INPUTS}, .measure-given-u`);
}

function showUnitNote(field, place, { values, u, lost }, units, clearedBy, column) {
  const rewritten = (note, count, hasU) =>
    count >= note.values.length && (note.u == null || hasU || !field.querySelector(U_INPUTS));
  const notes = pendingNotes(place, "unit").filter((note) => !rewritten(note, values.length, u != null));
  if (lost && (values.length || u != null)) {
    const unit = lost.find(({ label }) => unitKey(label) === unitKey(restored.writtenUnits[place])) ?? lost[0];
    notes.push({
      place,
      kind: "unit",
      from: lost[0].label,
      unit: unit.label,
      values: values.map((v) => fromDeclaredUnit(v, unit)),
      u: u == null ? null : fromDeclaredUnit(u, unit, { uncertainty: true }),
    });
  }
  for (const note of notes) {
    const done = () => {
      const inputs = [...field.querySelectorAll(clearedBy)].filter((i) => i.value.trim() !== "" && i.dataset.keptDefault == null);
      const uncertainties = inputs.filter((i) => i.matches(U_INPUTS));
      return rewritten(note, inputs.length - uncertainties.length, uncertainties.length > 0);
    };
    showStudentNote(field, unitChangeNote(note, units[0].label, column), clearedBy, note, done);
  }
}

function showStudentNote(field, text, clearedBy, note, done) {
  if (!state.draftPreviewPracticeId) showPrefillNote(field, text, clearedBy, { note }, done);
}

function fillInstrument(el, e) {
  const inst = el.querySelector(".measure-instrument");
  if (!inst) return;
  const scale = el.querySelector(".measure-scale");
  inst.value = e.instrument_id ?? "";
  if (inst.selectedIndex < 0) inst.value = "";
  populateScaleOptions(el);
  const autoScale = scale.value;
  scale.value = e.scale_id ?? "";
  if (scale.selectedIndex < 0) scale.value = autoScale;
  syncAppreciationField(el);
  const appreciation = el.querySelector(".measure-appreciation");
  const saved = appreciation ? savedAppreciation(e, selectedScale(el)) : null;
  if (saved != null) appreciation.value = saved;
  const courseId = state.practiceForm?.courseId;
  if (!courseId || (state.editingSubmissionId && courseId !== state.prefillCourseId)) return;
  const offered = new Set([...inst.options].map((o) => o.value));
  const instruments = (state.practiceForm?.instruments ?? []).filter((i) => offered.has(i.id));
  const selectors = inst.closest(".measure-selectors");
  const picks = ".measure-instrument, .measure-scale";
  const lost = e.appreciation == null ? e.lost_appreciation : { appreciation: e.appreciation, appreciation_unit: e.appreciation_unit };
  if (saved == null && lost) showPrefillNote(selectors, lostAppreciationNote(lost), `${picks}, .measure-appreciation`, { lostAppreciation: lost });
  const original = state.editingSubmissionId ? e : e.retired;
  if (original) showPrefillNote(selectors, retiredInstrumentNote(instruments, original), picks, { retired: selectedIds(original) });
}

const selectedIds = ({ instrument_id, scale_id }) => ({ instrument_id, scale_id });

function showPrefillNote(selectors, note, clearedBy, data = {}, done = () => true) {
  if (!note) return;
  const p = document.createElement("p");
  p.className = "warnings";
  p.textContent = note;
  for (const [key, value] of Object.entries(data)) p.dataset[key] = JSON.stringify(value);
  (selectors.closest(".measure-body") ?? selectors).after(p);
  const clear = (event) => {
    if (!event.target.matches(clearedBy) || !done()) return;
    p.remove();
    selectors.removeEventListener("change", clear);
  };
  selectors.addEventListener("change", clear);
}

function rowUnits(row) {
  const id = row.closest("[data-quantity-id]")?.dataset.quantityId;
  const q = state.practiceForm?.definition?.quantities?.find((quantity) => quantity.id === id);
  return q ? quantityUnits(q) : [{ label: "", factor: 1, offset: 0 }];
}

function fillReplicaRow(row, values) {
  const container = row.querySelector(".measure-values");
  if (!container) return;
  while (container.querySelectorAll(".replica").length < values.length) {
    container.insertAdjacentHTML("beforeend", renderReplicaInput(rowUnits(row)));
  }
  wireRemoveReplica(row);
  container.querySelectorAll(".measure-value").forEach((input, i) => {
    if (values[i] != null) input.value = values[i];
  });
}

submissionForm.addEventListener("submit", (event) => {
  event.preventDefault();
  submitFormSubmission().catch(showError);
});
measurementFields.addEventListener("input", (event) => delete event.target.dataset.keptDefault);
measurementFields.addEventListener("input", checkAppreciations);
measurementFields.addEventListener("change", checkAppreciations);
submitButton?.addEventListener("click", checkAppreciations);
measurementFields.addEventListener("input", scheduleDraftSave);
measurementFields.addEventListener("change", scheduleDraftSave);
studentComment?.addEventListener("input", scheduleDraftSave);
window.addEventListener("pagehide", flushDraftSave);
courseSelect.addEventListener("change", updateStudentSelectors);
async function recheckExistingReport() {
  if (state.editingSubmissionId || !practiceSelect.value) return;
  if (!state.practiceForm || measurementFields.dataset.practiceId !== practiceSelect.value) {
    return loadSubmissionForm().catch(showError);
  }
  saveDraft();
  const request = ++latestFormRequest;
  let notice = [];
  try {
    if ((await checkExistingReport(practiceSelect.value, request)) === "denied") notice = [SUBMIT_DENIED];
  } catch (error) {
    notice = [error.message, () => {
      showFormNotice();
      return recheckExistingReport();
    }];
  }
  if (request !== latestFormRequest) return;
  setFormLoading(false);
  showFormNotice(...notice);
}
groupSelect.addEventListener("change", () => {
  updateSubgroupSelector();
  syncDueState();
  if (state.editingSubmissionId || !practiceSelect.value) return;
  saveDraft();
  loadSubmissionForm().catch(showError);
});
subgroupSelect?.addEventListener("change", recheckExistingReport);
practiceSelect.addEventListener("change", () => {
  updateSubgroupSelector();
  loadSubmissionForm().catch(showError);
});
