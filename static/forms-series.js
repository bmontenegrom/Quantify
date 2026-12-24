import { showError } from "./toast.js";
import { state } from "./state.js";
import { measurementFields, practiceSelect } from "./dom.js";
import { postJson } from "./api.js";
import { uLabel, escapeHtml, symbolHtml, setDisplaySymbols, unitHtml, unitText, format, num, canReview, hasUncertainty, analysisSections, determinationsFor, expandDeterminationResults } from "./lib.js";
import { columnSections, definitionParts, definitionSections, formHelpHtml, partHelpHtml, formPracticeVersion, givenValueInputHtml, fixedGivenHtml, isFixedGiven, groupBySections, renderReplicaInput, quantityUnits, unitSelectHtml, instrumentSelectorsHtml, wireInstrumentSelectors, replicaInputHtml, cellReplicaValues, fromDeclaredUnit, unitConversion } from "./forms-shared.js";
import { chronoHelperSectionHtml, wireChronoHelpers } from "./forms-chrono.js";
import { quantityNameHtml, wireMeasurementRow, collectMeasurements, finalResultRowHtml, applyFormResultFormat } from "./forms.js";

export const SERIES_INITIAL_ROWS = 3;

export function renderSeriesTable(definition, quantityRowHtml) {
  const sharedRow = (q) =>
    q.per_determination && determinationsFor(definition, q.symbol) ? quantityRowHtml(q) : sharedRowHtml(q);
  const cols = definition.quantities.filter((q) => q.per_point && !q.is_given);
  const shared = definition.quantities.filter((q) => !q.per_point || q.is_given);
  const liveCols = liveIntermediates(definition);
  const header = cols
    .map((q) => `<th data-quantity-id="${escapeHtml(q.id)}">${symbolHtml(q.symbol)}${q.unit ? ` <span class="submission-meta">(${unitHtml(q.unit)})</span>` : ""}</th>`)
    .join("") + liveCols
    .map((c) => `<th>${symbolHtml(c.symbol)}${c.unit ? ` <span class="submission-meta">(${unitHtml(c.unit)})</span>` : ""}</th>`)
    .join("") + seriesPointResultCols()
    .map((p) => `<th>${symbolHtml(p.symbol)}${p.unit ? ` <span class="submission-meta">(${unitHtml(p.unit)})</span>` : ""}</th>`)
    .join("");
  const body = Array.from({ length: SERIES_INITIAL_ROWS }, () => seriesRowHtml(cols)).join("");
  const sections = definitionSections(definition);
  let sharedSection = "";
  const seriesPart = sections?.find((sec) => sec.series)?.id;
  const seriesSectionAttr = seriesPart ? ` data-section="${escapeHtml(seriesPart)}"` : "";
  if (sections && shared.length) {
    const { grouped, rest } = groupBySections(
      shared,
      sections.filter((sec) => !sec.series),
    );
    const finals = (definition.results ?? []).filter((r) => r.is_final);
    const blocks = grouped
      .filter(({ rows }) => rows.length)
      .map(({ sec, rows }) => {
        const secAttr = sec.id ? ` data-section="${escapeHtml(sec.id)}"` : "";
        const secFinals = finals.filter((r) => (sec.results ?? []).includes(r.symbol));
        const finalsHtml = secFinals.length
          ? `<h5 class="measurement-section-subtitle">Resultado final <span class="submission-meta">— opcional</span></h5>
             ${expandDeterminationResults(definition, secFinals).map((r) => finalResultRowHtml(r, sec.id ?? null)).join("")}`
          : "";
        return `<div class="shared-quantities measurement-section"${secAttr}><h4>${escapeHtml(sec.title)}</h4>${formHelpHtml(sec.help_text)}${rows.map(sharedRow).join("")}${finalsHtml}</div>`;
      });
    if (rest.length) {
      blocks.push(`<div class="shared-quantities"><h4>Medidas</h4>${rest.map(sharedRow).join("")}</div>`);
    }
    sharedSection = blocks.join("");
  } else if (shared.length) {
    sharedSection = `<div class="shared-quantities"><h4>Medidas</h4>${shared.map(sharedRow).join("")}</div>`;
  }
  const seriesHelp = columnSections(definition, sections ?? [])
    .map((sec) => `<h4 class="measurement-section-title">${escapeHtml(sec.title)}</h4>${formHelpHtml(sec.help_text)}`)
    .join("");
  const partsNote = definitionParts(definition).length
    ? `<p class="submission-meta">La entrega es única e incluye todas las partes: completá cada pestaña antes de entregar.</p>`
    : "";
  const hasChrono = definition.quantities.some((q) => q.input_widget === "cronometro");
  const chronoHelper = hasChrono ? chronoHelperSectionHtml() : "";
  measurementFields.innerHTML = `
    ${partsNote}
    ${partHelpHtml(definition)}
    ${sharedSection}
    <div${seriesSectionAttr}>
      ${seriesHelp}
      ${chronoHelper}
      <p class="submission-meta">Cargá un punto por fila. Las filas incompletas se ignoran. ${
        definition.analysis_kind === "curva"
          ? "Hacen falta al menos 2 puntos para graficar la curva."
          : "Hacen falta al menos 2 puntos para el ajuste."
      }</p>
      <div class="data-table-wrap">
        <table class="series-table data-table">
          <thead><tr>${header}<th></th></tr></thead>
          <tbody>${body}</tbody>
        </table>
      </div>
      <button type="button" class="add-series-row">＋ agregar punto</button>
      <section class="series-preview panel" aria-live="polite"></section>
    </div>
  `;
  measurementFields.querySelectorAll(".shared-quantities .measurement-row:not([data-final-result])").forEach(wireMeasurementRow);
  wireInstrumentSelectors(measurementFields);
  measurementFields.querySelector(".add-series-row").addEventListener("click", () => {
    const tbody = measurementFields.querySelector(".series-table tbody");
    const previous = [...(tbody.lastElementChild?.querySelectorAll(".unit-select") ?? [])];
    tbody.insertAdjacentHTML("beforeend", seriesRowHtml(cols));
    tbody.lastElementChild.querySelectorAll(".unit-select").forEach((sel, i) => {
      if (previous[i]) sel.selectedIndex = previous[i].selectedIndex;
    });
    wireSeriesRemove();
    updateSeriesLive();
    schedulePreview();
  });
  wireSeriesRemove();

  let previewTimer = null;
  const schedulePreview = () => {
    clearTimeout(previewTimer);
    previewTimer = setTimeout(updateRegressionPreview, 350);
  };
  measurementFields.querySelector(".series-table").addEventListener("input", (e) => {
    if (
      e.target.classList.contains("series-value") ||
      e.target.classList.contains("series-replica") ||
      e.target.classList.contains("unit-select")
    ) {
      updateSeriesMeans();
      updateSeriesLive();
      schedulePreview();
    }
  });
  measurementFields.querySelector(".series-table").addEventListener("change", () => {
    updateSeriesMeans();
    updateSeriesLive();
    schedulePreview();
  });
  measurementFields.querySelectorAll(".shared-quantities").forEach((sharedEl) => {
    const refresh = () => {
      schedulePreview();
      updateSeriesLive();
    };
    sharedEl.addEventListener("input", refresh);
    sharedEl.addEventListener("change", refresh);
  });
  updateSeriesMeans();
  updateSeriesLive();
  wireChronoHelpers();
}

export function refreshSeries() {
  updateSeriesMeans();
  updateSeriesLive();
  updateRegressionPreview().catch(showError);
}

function pointCount(measurements) {
  const series = new Set(
    (state.practiceForm?.definition?.quantities ?? []).filter((q) => q.per_point && !q.is_given).map((q) => q.id),
  );
  return measurements.filter((m) => series.has(m.quantity_id)).reduce(
    (n, m) => Math.max(n, m.point_replicas?.length ?? m.values.length),
    0,
  );
}

function previewUrl(action) {
  return `/api/practices/${encodeURIComponent(practiceSelect.value)}/${action}`;
}

function previewBody(measurements) {
  return {
    measurements,
    submission_id:
      state.editingPracticeId === practiceSelect.value ? state.editingSubmissionId : null,
    practice_version: formPracticeVersion(practiceSelect.value),
    draft: Boolean(state.draftPreviewPracticeId),
  };
}

let regressionPreviewRequest = 0;

async function updateRegressionPreview() {
  const request = ++regressionPreviewRequest;
  const container = measurementFields.querySelector(".series-preview");
  if (!container || !state.practiceForm) return;
  const measurements = collectMeasurements();
  if (pointCount(measurements) < 2) {
    container.innerHTML = `<p class="submission-meta">Cargá al menos 2 puntos completos para ver la vista previa.</p>`;
    return;
  }
  try {
    const full = await postJson(previewUrl("analyze-preview"), previewBody(measurements));
    if (request !== regressionPreviewRequest) return;
    const { regressionMarkup, scatterMarkup, derivedBlockMarkup } = await import("./analysis.js");
    if (request !== regressionPreviewRequest) return;
    setDisplaySymbols(state.practiceForm?.definition?.display_symbols);
    applyFormResultFormat();
    const analysis = analysisSections(full)
      .map((s) => s.analysis)
      .find((a) => a.regression || a.scatters?.length) ?? full;
    if (analysis.regression) {
      container.innerHTML = `<h4>Vista previa del ajuste</h4>${regressionMarkup(analysis.regression, analysis)}`;
      return;
    }
    const scatters = analysis.scatters ?? [];
    if (scatters.length) {
      const blocks = scatters
        .map((s) => {
          const heading = scatters.length > 1
            ? `<h5>${escapeHtml(s.y_label)} vs ${escapeHtml(s.x_label)}${s.x_log ? " (x log)" : ""}</h5>`
            : "";
          return `${heading}${scatterMarkup(s)}`;
        })
        .join("");
      const title = scatters.length > 1 ? "Vista previa de las curvas" : "Vista previa de la curva";
      const derivedHtml = canReview(state.user) ? derivedBlockMarkup(analysis.derived ?? [], undefined, analysis) : "";
      container.innerHTML = `<h4>${title}</h4>${blocks}${derivedHtml}`;
    } else {
      container.innerHTML = "";
    }
  } catch (error) {
    if (request !== regressionPreviewRequest) return;
    const stale = error.message?.includes("recargá");
    container.innerHTML = `<p class="submission-meta">${stale ? escapeHtml(error.message) : "No se pudo calcular la vista previa con los datos actuales."}</p>`;
  }
}

export function seriesRowHtml(cols) {
  const cells = cols
    .map((q) => {
      const n = q.repeated ? Number(q.replicas_per_point) || 0 : 0;
      if (n > 0) {
        const inputs = Array.from({ length: n }, (_, k) => replicaInputHtml(q.id, k)).join("");
        return `<td class="series-cell series-cell--replicas" style="--replicas: ${n}"><div class="series-input-wrap"><div class="series-replica-group">${inputs}</div>${unitSelectHtml(quantityUnits(q), { text: false })}</div><span class="series-mean submission-meta" data-unit="${escapeHtml(unitText(quantityUnits(q)[0]?.label))}">x̄ —</span></td>`;
      }
      return `<td class="series-cell"><div class="series-input-wrap"><input class="series-value" type="number" step="any" data-quantity-id="${escapeHtml(q.id)}" placeholder="valor" />${unitSelectHtml(quantityUnits(q), { text: false })}</div></td>`;
    })
    .join("");
  const liveCells = liveIntermediates()
    .map((c) => `<td class="series-live" data-live-symbol="${escapeHtml(c.symbol)}"><span class="series-live-value submission-meta">—</span></td>`)
    .join("");
  const pointResultCells = seriesPointResultCols()
    .map((p) => `<td class="series-point-result-cell"><input class="series-point-result" data-symbol="${escapeHtml(p.symbol)}" type="number" step="any" placeholder="${escapeHtml(p.symbol)}" /></td>`)
    .join("");
  return `<tr class="series-row">${cells}${liveCells}${pointResultCells}<td><button type="button" class="remove-series-row" title="Quitar">✕</button></td></tr>`;
}

function liveIntermediates(definition = state.practiceForm?.definition) {
  return (definition?.intermediates ?? []).filter((i) => i.show_live);
}

function seriesPointResultCols() {
  return state.practiceForm?.definition?.point_results ?? [];
}

export function seriesRowComplete(row) {
  return [...row.querySelectorAll(".series-cell")].every((cell) => {
    if (cell.querySelector(".series-replica")) {
      const reps = cellReplicaValues(cell);
      return reps.length > 0 && reps.every(Number.isFinite);
    }
    const raw = cell.querySelector(".series-value").value.trim();
    return raw !== "" && Number.isFinite(Number(raw));
  });
}

export function collectSeriesPointResults({ incomplete = false } = {}) {
  const out = [];
  let k = -1;
  measurementFields.querySelectorAll(".series-row").forEach((row) => {
    if (!incomplete && !seriesRowComplete(row)) return;
    k += 1;
    row.querySelectorAll(".series-point-result").forEach((input) => {
      const raw = input.value.trim();
      if (raw === "") return;
      const value = Number(raw);
      if (Number.isFinite(value)) out.push({ symbol: `${input.dataset.symbol}#${k}`, value, u_expanded: null });
    });
  });
  return out;
}

function sharedRowHtml(q) {
  if (isFixedGiven(q)) return fixedGivenHtml(q, quantityNameHtml(q));
  if (q.is_given) {
    const uField = !hasUncertainty(q)
      ? ""
      : `<label>Incertidumbre ${uLabel({ k: q.given_k })}
            <div class="replica-input-wrap"><input class="measure-given-u" type="number" step="any" min="0" placeholder="U" />${unitSelectHtml(quantityUnits(q))}</div>
          </label>`;
    return `
      <fieldset class="measurement-row measurement-row--given" data-quantity-id="${escapeHtml(q.id)}" data-is-given="1">
        <legend>${quantityNameHtml(q)}</legend>
        <div class="form-grid">
          <label>Valor
            <div class="replica-input-wrap">${givenValueInputHtml(q)}${unitSelectHtml(quantityUnits(q))}</div>
          </label>
          ${uField}
        </div>
      </fieldset>`;
  }
  return `
    <fieldset class="measurement-row" data-quantity-id="${escapeHtml(q.id)}">
      <legend>${quantityNameHtml(q)}</legend>
      <div class="measure-body${q.repeated ? " measure-body--stacked" : ""}">
        ${instrumentSelectorsHtml(state.practiceForm?.instruments ?? [], q)}
        <div class="measure-sep"></div>
        <div class="measure-right">
          <div class="measure-values" data-repeated="${q.repeated ? "1" : "0"}">${renderReplicaInput(quantityUnits(q), q.default_value)}</div>
          ${q.repeated ? `<button type="button" class="add-replica">＋ agregar réplica</button>` : ""}
        </div>
      </div>
    </fieldset>`;
}

let liveTimer = null;
let liveRequest = 0;

export function updateSeriesLive() {
  clearTimeout(liveTimer);
  liveRequest += 1;
  if (!liveIntermediates().length) return;
  liveTimer = setTimeout(refreshLiveValues, 250);
}

function liveValueHtml({ replicas, mean }) {
  if (replicas.length < 2) return num(mean);
  const lines = replicas.map((v, k) => `#${k + 1} ${num(v)}`);
  return [...lines, `x̄ ${num(mean)}`].join("<br>");
}

async function refreshLiveValues() {
  const request = liveRequest;
  const rowsEl = [...measurementFields.querySelectorAll(".series-row")];
  let rows = [];
  let error = "";
  if (rowsEl.some(seriesRowComplete)) {
    try {
      rows = await postJson(previewUrl("live-values"), previewBody(collectMeasurements()));
    } catch (e) {
      error = e.message ?? "No se pudo calcular";
    }
  }
  if (request !== liveRequest) return;
  let k = -1;
  rowsEl.forEach((row) => {
    const values = seriesRowComplete(row) ? rows[++k] ?? [] : [];
    row.querySelectorAll(".series-live").forEach((cell) => {
      const live = values.find((v) => v.symbol === cell.dataset.liveSymbol);
      const out = cell.querySelector(".series-live-value");
      out.innerHTML = live ? liveValueHtml(live) : "—";
      out.title = error;
    });
  });
}

export function updateSeriesMeans() {
  measurementFields.querySelectorAll(".series-cell--replicas").forEach((cell) => {
    const meanEl = cell.querySelector(".series-mean");
    if (!meanEl) return;
    const reps = cellReplicaValues(cell);
    const valid = reps.filter((n) => Number.isFinite(n));
    if (valid.length === 0) {
      meanEl.textContent = "x̄ —";
      return;
    }
    const mean = fromDeclaredUnit(valid.reduce((a, b) => a + b, 0) / valid.length, unitConversion(cell));
    const unit = cell.querySelector(".unit-select")?.selectedOptions[0]?.textContent ?? meanEl.dataset.unit;
    meanEl.textContent = `x̄ ${format(mean)}${unit ? ` ${unit}` : ""} (n=${valid.length})`;
  });
}

export function wireSeriesRemove() {
  const rows = measurementFields.querySelectorAll(".series-row");
  measurementFields.querySelectorAll(".remove-series-row").forEach((btn) => {
    btn.onclick = () => {
      if (measurementFields.querySelectorAll(".series-row").length <= 1) return;
      btn.closest(".series-row").remove();
      wireSeriesRemove();
      measurementFields.querySelector(".series-table").dispatchEvent(new Event("change", { bubbles: true }));
    };
    btn.style.visibility = rows.length <= 1 ? "hidden" : "visible";
  });
}
