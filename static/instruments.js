import { afterSaving, showError, toastIfAway } from "./toast.js";
import { canLeaveBoard } from "./group-board.js";
import { state } from "./state.js";
import { instrumentCatalog, instrumentWorkspace, instrumentCourseFilter, instrumentStatus } from "./dom.js";
import { fetchJson, postJson, deleteJson, errorText } from "./api.js";
import { MAGNITUDES_LIST, ensureMagnitudesList } from "./magnitudes.js";
import { escapeHtml, format, openCourses, scalePayload, downloadJson, readJsonFile, groupByBaseName, clearSent, keepTyped, mountTable, resetTableSearch, tableQuery, tableView } from "./lib.js";
import { selectView } from "./navigation.js";

const managedCourses = () => {
  const managed = (state.academic?.courses ?? []).filter((c) => c.can_manage);
  const open = openCourses({ courses: managed });
  return [...open, ...managed.filter((c) => !open.includes(c))];
};

export function renderInstrumentCourseOptions() {
  const options = managedCourses()
    .map((c) => `<option value="${escapeHtml(c.id)}">${escapeHtml(c.name)} (${escapeHtml(c.term)})${c.active === false ? " (archivado)" : ""}</option>`)
    .join("");
  instrumentCourseFilter.innerHTML = options;
  if (!managedCourses().some((c) => c.id === state.instrumentCourseId)) {
    state.instrumentCourseId = managedCourses()[0]?.id ?? null;
  }
  instrumentCourseFilter.value = state.instrumentCourseId ?? "";
}

const round = { requested: 0, applied: 0 };
let listedCourseId = null;

async function loadInstruments() {
  const courseId = state.instrumentCourseId || managedCourses()[0]?.id;
  if (!courseId) { state.instruments = []; return; }
  state.instrumentCourseId = courseId;
  const request = ++round.requested;
  const current = () => courseId === state.instrumentCourseId && request > round.applied;
  const instruments = await fetchJson(`/api/instruments?course_id=${encodeURIComponent(courseId)}`).catch((error) => {
    if (current()) throw error;
  });
  if (!current()) return;
  round.applied = request;
  listedCourseId = courseId;
  state.instruments = instruments;
}

export const redrawInstruments = () => keepTyped(document.querySelector("#instruments-view"), renderInstrumentsPage);

export async function refreshInstruments({ typed = true } = {}) {
  const draw = typed ? redrawInstruments : renderInstrumentsPage;
  try {
    await loadInstruments();
    draw();
  } catch (error) {
    if (listedCourseId !== state.instrumentCourseId) {
      state.instruments = [];
      listedCourseId = null;
      draw();
    }
    withInstrumentError(error.message);
  }
}

export function renderInstrumentsPage() {
  if (state.side === "take") return;
  ensureMagnitudesList();
  const archived = managedCourses().find((c) => c.id === state.instrumentCourseId)?.active === false;
  document.querySelector("#instruments-view")?.toggleAttribute("data-archived", archived);
  renderInstrumentDirectory();
  if (!instrumentWorkspace) return;

  const item = state.instruments.find((i) => i.id === state.activeInstrumentId);
  if (!item) {
    instrumentWorkspace.innerHTML = "";
    instrumentWorkspace.classList.add("hidden");
    instrumentCatalog.closest(".panel")?.classList.remove("hidden");
    return;
  }

  instrumentWorkspace.innerHTML = `
    <div class="workspace-head">
      <div>
        <button type="button" class="back-link" id="instrument-workspace-back">Volver al listado</button>
        <h3>${escapeHtml(item.name)}</h3>
        <p class="submission-meta">${escapeHtml(item.quantity)} · ${escapeHtml(item.unit)} · <span class="status-chip">${escapeHtml(item.kind)}</span></p>
      </div>
      <div class="metrics compact-metrics">
        <div class="metric">
          <div class="metric-label">Escalas</div>
          <div class="metric-value">${item.scales.length}</div>
        </div>
      </div>
    </div>

    <div class="workspace-grid">
      <section class="panel workspace-panel">
        <h3>Datos del instrumento</h3>
        ${renderInstrumentProfileForm(item)}
      </section>
      <section class="panel workspace-panel open-only">
        <h3>Nueva escala</h3>
        ${renderScaleForm(null, item.id)}
      </section>
    </div>

    <section class="panel workspace-panel">
      <div class="list-head">
        <h3>Escalas</h3>
        <span class="submission-meta">${escapeHtml(state.instrumentActionStatus)}</span>
      </div>
      ${renderScalesList(item)}
    </section>
  `;

  instrumentWorkspace.classList.remove("hidden");
  instrumentCatalog.closest(".panel")?.classList.add("hidden");

  instrumentWorkspace.querySelector("#instrument-workspace-back")?.addEventListener("click", closeInstrumentWorkspace);
  instrumentWorkspace.querySelector("#instrument-profile-form")?.addEventListener("submit", saveInstrumentEdit);
  const newScaleForm = instrumentWorkspace.querySelector("#new-scale-form");
  if (newScaleForm) {
    wireScaleBModelToggle(newScaleForm);
    newScaleForm.addEventListener("submit", saveNewScale);
  }
  instrumentWorkspace.querySelectorAll("[data-edit-scale]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.editingScaleId = state.editingScaleId === btn.dataset.scaleId ? null : btn.dataset.scaleId;
      renderInstrumentsPage();
    });
  });
  instrumentWorkspace.querySelectorAll("[data-delete-scale]").forEach((btn) => {
    btn.addEventListener("click", () => deleteScale(btn.dataset.scaleId, item.id));
  });
  instrumentWorkspace.querySelectorAll("[data-cancel-scale]").forEach((btn) => {
    btn.addEventListener("click", () => { state.editingScaleId = null; renderInstrumentsPage(); });
  });
  instrumentWorkspace.querySelectorAll("[data-edit-scale-form]").forEach((form) => {
    wireScaleBModelToggle(form);
    form.addEventListener("submit", saveEditScale);
  });
}

function renderInstrumentDirectory() {
  if (!instrumentCatalog || !state.academic) return;

  const courseId = state.instrumentCourseId ?? "";
  const tableKey = `instruments:${courseId}`;
  const fields = (i) => [i.name, i.kind, i.quantity, i.unit, i.scales.length];
  const cells = (item, name) => `
      <td class="directory-primary">${name}</td>
      <td><span class="status-chip">${escapeHtml(item.kind)}</span></td>
      <td>${escapeHtml(item.quantity)}</td>
      <td>${escapeHtml(item.unit)}</td>
      <td><strong>${item.scales.length}</strong></td>
      <td class="directory-actions">
        <button type="button" data-instrument-open data-instrument-id="${escapeHtml(item.id)}">Editar</button>
        <button type="button" class="btn-danger open-only" data-instrument-delete data-instrument-id="${escapeHtml(item.id)}">Eliminar</button>
      </td>`;
  const row = (group) => {
    const [first] = group.members;
    if (group.members.length === 1) return `<tr>${cells(first, `<strong>${escapeHtml(first.name)}</strong>`)}</tr>`;
    const query = tableQuery(state.tables, tableKey).trim();
    const matches = (item) => query && tableView([item], { query, fields }).total > 0;
    return `
      <tr class="instrument-group-row">
        <td colspan="6"><strong>${escapeHtml(group.base)}</strong> <span class="submission-meta">· ${group.members.length} ${new Set(group.members.map((i) => i.quantity)).size === group.members.length ? "magnitudes" : "variantes"}</span></td>
      </tr>
      ${group.members.map((item) => `
      <tr class="instrument-sub-row${matches(item) ? " table-match" : ""}">${cells(item, `<span title="${escapeHtml(item.name)}">${escapeHtml(item.name.slice(group.base.length).trim() || item.name)}</span>`)}</tr>`).join("")}`;
  };
  const joined = (group, key) => group.members.map((i) => i[key]).join(" ");

  const exportImportBar = `
    <div class="detail-actions instrument-toolbar">
      <button type="button" id="instrument-export-btn">Exportar JSON</button>
      <button type="button" id="instrument-import-btn" class="open-only">Importar JSON</button>
      <input type="file" id="instrument-import-file" accept=".json,application/json" class="hidden" />
      <span id="instrument-import-status" class="submission-meta"></span>
    </div>
    <div class="panel instrument-new-panel open-only">
      <h3>Nuevo instrumento</h3>
      <form id="new-instrument-form" class="detail-form detail-form-grid">
        <input name="course_id" type="hidden" value="${escapeHtml(courseId)}" />
        <label>Nombre <input name="name" required placeholder="Tester A830L" /></label>
        <label>Tipo
          <select name="kind" required>
            <option value="digital">digital</option>
            <option value="analogico">analogico</option>
          </select>
        </label>
        <label>Magnitud <input name="quantity" required list="${MAGNITUDES_LIST}" placeholder="corriente" /></label>
        <label>Unidad <input name="unit" required placeholder="A" /></label>
        <div class="detail-actions">
          <button type="submit">Crear instrumento</button>
          <span id="new-instrument-status" class="submission-meta"></span>
        </div>
      </form>
    </div>
  `;

  instrumentCatalog.innerHTML = `${exportImportBar}<div data-table-box></div>`;
  mountTable(instrumentCatalog.querySelector("[data-table-box]"), state.tables, tableKey, groupByBaseName(state.instruments), {
    columns: [
      { label: "Nombre", sort: (g) => g.base },
      { label: "Tipo", sort: (g) => joined(g, "kind") },
      { label: "Magnitud", sort: (g) => joined(g, "quantity") },
      { label: "Unidad", sort: (g) => joined(g, "unit") },
      { label: "Escalas", sort: (g) => g.members.reduce((n, i) => n + i.scales.length, 0) },
      { label: "Acciones" },
    ],
    fields,
    members: (g) => g.members,
    id: (g) => g.members.map((i) => i.id),
    row,
    noun: ["instrumento", "instrumentos"],
    empty: "No hay instrumentos para este curso.",
    wire: (box) => {
      box.querySelectorAll("[data-instrument-open]").forEach((btn) => {
        btn.addEventListener("click", () => openInstrumentWorkspace(btn.dataset.instrumentId));
      });
      box.querySelectorAll("[data-instrument-delete]").forEach((btn) => {
        btn.addEventListener("click", () => deleteInstrument(btn.dataset.instrumentId));
      });
    },
  });
  instrumentCatalog.querySelector("#new-instrument-form")?.addEventListener("submit", saveNewInstrument);
  instrumentCatalog.querySelector("#instrument-export-btn")?.addEventListener("click", exportInstruments);
  instrumentCatalog.querySelector("#instrument-import-btn")?.addEventListener("click", () => {
    instrumentCatalog.querySelector("#instrument-import-file")?.click();
  });
  instrumentCatalog.querySelector("#instrument-import-file")?.addEventListener("change", importInstruments);
}

function renderInstrumentProfileForm(item) {
  return `
    <form id="instrument-profile-form" class="detail-form detail-form-grid">
      <input name="id" type="hidden" value="${escapeHtml(item.id)}" />
      <label>Nombre <input name="name" value="${escapeHtml(item.name)}" required /></label>
      <label>Tipo
        <select name="kind" required>
          ${["digital", "analogico"].map((k) => `<option value="${k}" ${k === item.kind ? "selected" : ""}>${k}</option>`).join("")}
        </select>
      </label>
      <label>Magnitud <input name="quantity" value="${escapeHtml(item.quantity)}" required list="${MAGNITUDES_LIST}" /></label>
      <label>Unidad <input name="unit" value="${escapeHtml(item.unit)}" required /></label>
      <div class="detail-actions">
        <button type="submit" class="open-only">Guardar cambios</button>
        <span class="submission-meta">${escapeHtml(state.instrumentActionStatus)}</span>
      </div>
    </form>
  `;
}

function renderScaleForm(scale, instrumentId) {
  const v = (field) => scale ? escapeHtml(String(scale[field] ?? "")) : "";
  const bModel = scale?.b_model ?? "resolucion";
  const isApre = bModel === "apreciacion";
  const isFab = bModel === "fabricante";
  const formId = scale ? "edit-scale-form" : "new-scale-form";
  const formAttr = scale ? `data-edit-scale-form data-scale-id="${escapeHtml(scale.id)}"` : "";
  return `
    <form id="${formId}" class="detail-form detail-form-grid" ${formAttr}>
      <input name="instrument_id" type="hidden" value="${escapeHtml(instrumentId)}" />
      ${scale ? `<input name="scale_id" type="hidden" value="${escapeHtml(scale.id)}" />` : ""}
      <label>Etiqueta <input name="label" value="${v("label")}" required placeholder="200 uA" /></label>
      <label>Unidad <input name="unit" value="${v("unit")}" required placeholder="A" /></label>
      <label>Modelo de incertidumbre tipo B
        <select name="b_model" required>
          ${["resolucion", "apreciacion", "fabricante"].map((m) => `<option value="${m}" ${m === bModel ? "selected" : ""}>${m}</option>`).join("")}
        </select>
      </label>
      <label>Paso / Resolución <input name="step" type="number" step="any" value="${v("step")}" required placeholder="0.1e-6" /></label>
      <label>Fondo de escala <input name="full_scale" type="number" step="any" value="${v("full_scale")}" placeholder="200e-6" /></label>
      <label class="scale-field-apre ${isApre ? "" : "hidden"}">
        Apreciación <input name="appreciation" type="number" step="any" value="${v("appreciation")}" placeholder="0.5" />
      </label>
      <label>Calibración % lectura <input name="u_cal_pct" type="number" step="any" value="${v("u_cal_pct")}" placeholder="0" /></label>
      <label>Calibración fija <input name="u_cal_fixed" type="number" step="any" value="${v("u_cal_fixed")}" placeholder="0" /></label>
      <div class="scale-fields-fab ${isFab ? "" : "hidden"}">
        <label>Espec. % lectura <input name="spec_pct_reading" type="number" step="any" value="${v("spec_pct_reading")}" placeholder="1.0" /></label>
        <label>Espec. coef. paso <input name="spec_step_coeff" type="number" step="any" value="${v("spec_step_coeff")}" placeholder="5.0" /></label>
        <label>Espec. fijo <input name="spec_fixed" type="number" step="any" value="${v("spec_fixed")}" placeholder="0.0" /></label>
        <label>Res. interna (Ω) <input name="internal_res" type="number" step="any" value="${v("internal_res")}" /></label>
        <label>Incert. Res. interna <input name="internal_res_u" type="number" step="any" value="${v("internal_res_u")}" /></label>
      </div>
      <div class="detail-actions">
        <button type="submit">${scale ? "Guardar" : "Agregar escala"}</button>
        ${scale ? `<button type="button" data-cancel-scale>Cancelar</button>` : ""}
      </div>
    </form>
  `;
}

function wireScaleBModelToggle(form) {
  const select = form.querySelector('[name="b_model"]');
  if (!select) return;
  const update = () => {
    const val = select.value;
    form.querySelector(".scale-field-apre")?.classList.toggle("hidden", val !== "apreciacion");
    form.querySelector(".scale-fields-fab")?.classList.toggle("hidden", val !== "fabricante");
  };
  select.addEventListener("change", update);
}

function renderScalesList(item) {
  if (item.scales.length === 0) return `<p class="submission-meta">Sin escalas. Agrega una desde el panel superior.</p>`;

  const rows = item.scales.flatMap((scale) => {
    const baseRow = `
      <tr>
        <td class="directory-primary"><strong>${escapeHtml(scale.label)}</strong></td>
        <td><span class="status-chip">${escapeHtml(scale.b_model)}</span></td>
        <td>${format(scale.step)}</td>
        <td>${scale.full_scale != null ? format(scale.full_scale) : "-"}</td>
        <td>${escapeHtml(scale.unit)}</td>
        <td class="directory-actions">
          <button type="button" class="open-only" data-edit-scale data-scale-id="${escapeHtml(scale.id)}">${state.editingScaleId === scale.id ? "Cerrar" : "Editar"}</button>
          <button type="button" class="btn-danger open-only" data-delete-scale data-scale-id="${escapeHtml(scale.id)}">Eliminar</button>
        </td>
      </tr>
    `;
    const editRow = state.editingScaleId === scale.id
      ? `<tr><td colspan="6" class="scale-edit-cell">${renderScaleForm(scale, item.id)}</td></tr>`
      : "";
    return [baseRow, editRow];
  });

  return `
    <div class="data-table-wrap">
      <table class="data-table">
        <thead>
          <tr>
            <th>Etiqueta</th>
            <th>Modelo</th>
            <th>Paso</th>
            <th>Fondo</th>
            <th>Unidad</th>
            <th>Acciones</th>
          </tr>
        </thead>
        <tbody>${rows.join("")}</tbody>
      </table>
    </div>
  `;
}

export function openInstrumentWorkspace(instrumentId) {
  if (!canLeaveBoard(null)) return;
  state.activeInstrumentId = instrumentId;
  state.instrumentActionStatus = "";
  state.editingScaleId = null;
  renderInstrumentsPage();
  selectView("instruments");
}

export function closeInstrumentWorkspace() {
  state.activeInstrumentId = null;
  state.instrumentActionStatus = "";
  state.editingScaleId = null;
  renderInstrumentsPage();
}

async function saveNewInstrument(event) {
  event.preventDefault();
  const status = instrumentCatalog.querySelector("#new-instrument-status");
  try {
    if (status) status.textContent = "";
    const form = event.currentTarget;
    const payload = Object.fromEntries(new FormData(form).entries());
    const table = `instruments:${state.instrumentCourseId ?? ""}`;
    const query = tableQuery(state.tables, table);
    const created = await postJson("/api/instruments", payload);
    form.reset();
    form.querySelector('[name="course_id"]').value = state.instrumentCourseId ?? "";
    try {
      await loadInstruments();
    } catch (error) {
      withInstrumentError(`Instrumento creado, pero no se pudo actualizar la lista: ${error.message}`);
      return;
    }
    if (table === `instruments:${state.instrumentCourseId ?? ""}`) resetTableSearch(state.tables, table, created.id, query);
    renderInstrumentsPage();
    withInstrumentStatus("Instrumento creado");
  } catch (error) {
    if (status) status.textContent = error.message;
    else withInstrumentStatus(error.message);
    toastIfAway("instruments", error.message);
  }
}

async function saveInstrumentEdit(event) {
  event.preventDefault();
  const payload = Object.fromEntries(new FormData(event.currentTarget).entries());
  try {
    state.instrumentActionStatus = "";
    await postJson(`/api/instruments/${payload.id}`, {
      name: payload.name,
      kind: payload.kind,
      quantity: payload.quantity,
      unit: payload.unit,
    });
    state.instrumentActionStatus = "Cambios guardados";
    await afterSaving(loadInstruments());
    renderInstrumentsPage();
  } catch (error) {
    instrumentActionFailed(error.message);
  }
}

function scalePayloadFromForm(form) {
  return scalePayload(Object.fromEntries(new FormData(form).entries()));
}

async function saveNewScale(event) {
  event.preventDefault();
  const form = event.currentTarget;
  const instrumentId = form.querySelector('[name="instrument_id"]').value;
  try {
    await postJson(`/api/instruments/${instrumentId}/scales`, scalePayloadFromForm(form));
    clearSent(form);
    state.editingScaleId = null;
    try {
      await loadInstruments();
      state.instrumentActionStatus = "Escala agregada";
    } catch (error) {
      state.instrumentActionStatus = `Escala agregada, pero no se pudo actualizar la lista: ${error.message}`;
      redrawInstruments();
      toastIfAway("instruments", state.instrumentActionStatus);
      return;
    }
    renderInstrumentsPage();
  } catch (error) {
    instrumentActionFailed(error.message);
  }
}

async function saveEditScale(event) {
  event.preventDefault();
  const form = event.currentTarget;
  const instrumentId = form.querySelector('[name="instrument_id"]').value;
  const scaleId = form.querySelector('[name="scale_id"]').value;
  try {
    await postJson(`/api/instruments/${instrumentId}/scales/${scaleId}`, scalePayloadFromForm(form));
    state.editingScaleId = null;
    await afterSaving(loadInstruments());
    state.instrumentActionStatus = "Escala actualizada";
    renderInstrumentsPage();
  } catch (error) {
    instrumentActionFailed(error.message);
  }
}

async function deleteScale(scaleId, instrumentId) {
  if (!window.confirm("¿Eliminar esta escala? Esta accion no se puede deshacer.")) return;
  try {
    await deleteJson(`/api/instruments/${instrumentId}/scales/${scaleId}`);
    state.editingScaleId = null;
    await afterSaving(loadInstruments());
    state.instrumentActionStatus = "Escala eliminada";
    renderInstrumentsPage();
  } catch (error) {
    instrumentActionFailed(error.message);
  }
}

async function deleteInstrument(instrumentId) {
  const item = state.instruments.find((i) => i.id === instrumentId);
  const extra = item?.scales.length ? ` y sus ${item.scales.length} escala(s)` : "";
  if (!window.confirm(`¿Eliminar el instrumento "${item?.name ?? ""}"${extra}? Esta accion no se puede deshacer.`)) return;
  try {
    withInstrumentStatus("");
    await deleteJson(`/api/instruments/${instrumentId}`);
    await afterSaving(loadInstruments());
    renderInstrumentsPage();
    withInstrumentStatus("Instrumento eliminado");
  } catch (error) {
    withInstrumentError(error.message);
  }
}

async function exportInstruments() {
  try {
    withInstrumentStatus("");
    const courseId = state.instrumentCourseId;
    const data = await fetchJson(`/api/instruments/export?course_id=${encodeURIComponent(courseId)}`);
    downloadJson(data, "instrumentos.json");
    withInstrumentStatus("Catalogo exportado");
  } catch (error) {
    withInstrumentError(error.message);
  }
}

async function importInstruments(event) {
  const file = event.target.files?.[0];
  if (!file) return;
  const importStatus = instrumentCatalog.querySelector("#instrument-import-status");
  try {
    if (importStatus) importStatus.textContent = "Importando...";
    const table = `instruments:${state.instrumentCourseId ?? ""}`;
    const query = tableQuery(state.tables, table);
    const catalog = await readJsonFile(file);
    await postJson("/api/instruments/import", {
      course_id: state.instrumentCourseId,
      instruments: catalog.instruments,
    });
    event.target.value = "";
    if (importStatus) importStatus.textContent = "";
    try {
      await loadInstruments();
    } catch (error) {
      withInstrumentError(`Instrumentos importados, pero no se pudo actualizar la lista: ${error.message}`);
      return;
    }
    if (table === `instruments:${state.instrumentCourseId ?? ""}`) resetTableSearch(state.tables, table, null, query);
    renderInstrumentsPage();
    withInstrumentStatus(`${catalog.instruments?.length ?? 0} instrumentos importados`);
  } catch (error) {
    if (importStatus) importStatus.textContent = error.message;
    else withInstrumentStatus(error.message);
    toastIfAway("instruments", error.message);
    event.target.value = "";
  }
}

function instrumentActionFailed(message) {
  state.instrumentActionStatus = message;
  redrawInstruments();
  toastIfAway("instruments", message);
}

function withInstrumentError(message) {
  withInstrumentStatus(message);
  toastIfAway("instruments", message);
}

function withInstrumentStatus(message) {
  if (instrumentStatus) instrumentStatus.textContent = message;
  if (message) window.setTimeout(() => { if (instrumentStatus) instrumentStatus.textContent = ""; }, 3000);
}

instrumentCourseFilter.addEventListener("change", () => {
  state.instrumentCourseId = instrumentCourseFilter.value;
  state.activeInstrumentId = null;
  state.editingScaleId = null;
  refreshInstruments({ typed: false }).catch(showError);
});
