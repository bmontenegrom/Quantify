import { state } from "./state.js";
import { U_LABEL, escapeHtml, symbolHtml, setDisplaySymbols, setResultFormat, inlineMathHtml, unitHtml, format, num, canReview, measureText, measureParts, cssEscape, hasUncertainty, analysisSections, expandDeterminationResults } from "./lib.js";
import { postJson } from "./api.js";
import { submissionHeader, teacherCommentMarkup, studentCommentMarkup, editBannerMarkup, renderReviewForm, saveReview } from "./submissions.js";
import { openSubmissionWorkspace } from "./submissions.js";
import { measuredVsTheoreticalMarkup, comparisonMarkup, pointResultsComparisonMarkup } from "./analysis-compare.js";
import { membersEditorMarkup, wireMembersEditor } from "./analysis-members.js";
import { regressionMarkup, scatterMarkup } from "./analysis-plots.js";
export { regressionMarkup, scatterMarkup };

export function renderAnalysis(target, submission, includeReview = false, definition = null) {
  const pairs = new Map(Object.entries(submission.comparisons ?? {}));
  setDisplaySymbols(submission.display_symbols);
  setResultFormat({ u_sig_figs: submission.u_sig_figs, notation: submission.notation });
  target.classList.remove("detail-empty");

  if (submission.entry_mode === "form") {
    const isTeacher = canReview(state.user);
    const studentResults = submission.student_results ?? [];
    const sections = submission.analysis ? analysisSections(submission.analysis) : [];
    let body = "";
    if (submission.analysis) {
      body += formAnalysisMarkup(submission.analysis, pairs);
      if (studentResults.length) {
        const tolerances = { ...(submission.result_tolerances ?? {}) };
        for (const r of expandDeterminationResults(definition, definition?.results ?? [])) {
          if (r.base && !r.determination && tolerances[r.base] != null) tolerances[r.symbol] ??= tolerances[r.base];
        }
        const finalAggregateSymbols = new Set(
          (definition?.aggregates ?? []).filter((a) => a.is_final).map((a) => a.symbol),
        );
        for (const { title, analysis } of sections) {
          const comparableAggregates = (analysis.aggregates ?? [])
            .filter((a) => finalAggregateSymbols.has(a.symbol))
            .map((a) => ("u_expanded" in a ? a : { ...a, has_uncertainty: false }));
          body += comparisonMarkup(
            [...(analysis.derived ?? []), ...comparableAggregates],
            studentResults,
            tolerances,
            title,
          );
          for (const [k, det] of (analysis.determinations ?? []).entries()) {
            const suffix = `#${k + 1}`;
            const own = new Set((det.derived ?? []).map((d) => d.symbol));
            const mine = studentResults
              .filter((s) => s.symbol.endsWith(suffix) && own.has(s.symbol.slice(0, -suffix.length)))
              .map((s) => ({ ...s, symbol: s.symbol.slice(0, -suffix.length) }));
            if (mine.length) {
              body += comparisonMarkup(det.derived ?? [], mine, tolerances, title ? `${title} — ${det.label}` : det.label);
            }
          }
          body += pointResultsComparisonMarkup(analysis, studentResults, title);
        }
      }
    } else {
      body += `<p class="submission-meta">El docente todavia no habilito los resultados de esta entrega.</p>`;
    }
    body += measurementMetaMarkup(submission, definition);
    body += studentResultsFormMarkup(submission, definition, isTeacher);
    target.innerHTML = `
      ${submissionHeader(submission)}
      ${teacherCommentMarkup(submission)}
      ${studentCommentMarkup(submission)}
      ${!isTeacher ? editBannerMarkup(submission) : ""}
      ${body}
      ${includeReview ? renderReviewForm(submission) : ""}
      ${includeReview ? membersEditorMarkup(submission) : ""}
    `;
    target
      .querySelector(".edit-submission-btn")
      ?.addEventListener("click", () =>
        import("./forms.js").then(({ startEditSubmission }) => startEditSubmission(submission))
      );
    target
      .querySelector(".cancel-submission-btn")
      ?.addEventListener("click", (event) =>
        import("./forms.js").then(({ cancelSubmission }) =>
          cancelSubmission(submission, event.currentTarget.closest(".edit-banner"))
        )
      );
    const reviewForm = target.querySelector(".review-form");
    if (reviewForm) reviewForm.addEventListener("submit", (event) => saveReview(event, submission.id, definition));
    const studentForm = target.querySelector(".student-results-form");
    const studentLocked = submission.results_visible_to_student || submission.course_active === false;
    if (studentForm && (isTeacher || !studentLocked)) {
      studentForm.addEventListener("submit", (event) => saveStudentResults(event, submission.id));
    }
    wireMembersEditor(target, submission.id);
    return;
  }

  const analysis = submission.analysis;
  const regression = analysis.regression;
  target.innerHTML = `
    ${submissionHeader(submission)}
    ${teacherCommentMarkup(submission)}
    ${studentCommentMarkup(submission)}

    <div class="metrics">
      <div class="metric">
        <div class="metric-label">Filas</div>
        <div class="metric-value">${analysis.row_count}</div>
      </div>
      <div class="metric">
        <div class="metric-label">Columnas numericas</div>
        <div class="metric-value">${analysis.numeric_columns.length}</div>
      </div>
      <div class="metric">
        <div class="metric-label">Advertencias</div>
        <div class="metric-value">${analysis.warnings.length}</div>
      </div>
    </div>

    ${renderStats(analysis.numeric_columns)}
    ${regression ? renderRegression(regression) : ""}
    ${renderWarnings(analysis.warnings)}
    ${includeReview ? renderReviewForm(submission) : ""}
  `;

  const reviewForm = target.querySelector(".review-form");
  if (reviewForm) reviewForm.addEventListener("submit", (event) => saveReview(event, submission.id));
}

function renderStats(columns) {
  if (columns.length === 0) return `<p class="submission-meta">No se detectaron columnas numericas.</p>`;
  return `
    <h3>Estadistica por columna</h3>
    <div class="metrics">
      ${columns
        .map(
          (column) => `
          <div class="metric">
            <div class="metric-label">${escapeHtml(column.name)}</div>
            <div>n=${column.count}</div>
            <div>media=${format(column.mean)}</div>
            <div>sd=${format(column.std_dev)}</div>
            <div>min=${format(column.min)} max=${format(column.max)}</div>
          </div>
        `,
        )
        .join("")}
    </div>
  `;
}

function renderRegression(regression) {
  return `
    <h3>Ajuste lineal automatico</h3>
    <div class="metric">
      <div>${escapeHtml(regression.y_column)} = ${format(regression.slope)} * ${escapeHtml(regression.x_column)} + ${format(regression.intercept)}</div>
      <div class="submission-meta">R2 = ${format(regression.r_squared)}</div>
    </div>
  `;
}

function renderWarnings(warnings) {
  if (warnings.length === 0) return "";
  return `
    <div class="warnings">
      <strong>Advertencias</strong>
      ${warnings.slice(0, 8).map((warning) => `<span>${escapeHtml(warning)}</span>`).join("")}
      ${warnings.length > 8 ? `<span>${warnings.length - 8} mas...</span>` : ""}
    </div>
  `;
}

function measurementMetaMarkup(submission, definition) {
  const meta = submission.measurement_meta;
  if (!meta || typeof meta !== "object") return "";
  const labelFor = (qid) => {
    const fromAnalysis = (submission.analysis?.quantities ?? []).find((q) => q.quantity_id === qid);
    if (fromAnalysis) return `${inlineMathHtml(fromAnalysis.name)} (${symbolHtml(fromAnalysis.symbol)})`;
    const fromDef = (definition?.quantities ?? []).find((q) => q.id === qid);
    if (fromDef) return `${inlineMathHtml(fromDef.name)} (${symbolHtml(fromDef.symbol)})`;
    return escapeHtml(qid);
  };
  const blocks = Object.entries(meta)
    .map(([qid, m]) => {
      const discarded = m?.discarded ?? [];
      const bins = m?.bins;
      if (!discarded.length && !bins) return "";
      return `<div class="meta-block">
        <strong>${labelFor(qid)}</strong>${bins ? ` <span class="submission-meta">· ${escapeHtml(String(bins))} intervalos</span>` : ""}
        ${
          discarded.length
            ? `<div class="submission-meta">Puntos descartados (${discarded.length}): ${discarded.map((v) => Number(v).toFixed(3)).join(", ")}</div>`
            : `<div class="submission-meta">Sin puntos descartados.</div>`
        }
      </div>`;
    })
    .filter(Boolean)
    .join("");
  if (!blocks) return "";
  return `<section class="panel meta-panel"><h4>Depuración de series</h4>${blocks}</section>`;
}

function quantitiesTableMarkup(quantities) {
  if (!quantities.length) return `<p class="submission-meta">Sin magnitudes cargadas.</p>`;
  return `
    <div class="data-table-wrap">
      <table class="data-table">
        <thead>
          <tr><th>Magnitud</th><th>n</th><th>media</th><th>s</th><th>u_A</th><th>u_B</th><th>u_c</th><th>${U_LABEL}</th></tr>
        </thead>
        <tbody>
          ${quantities
            .map(
              (q) => `
              <tr>
                <td class="directory-primary"><strong>${symbolHtml(q.symbol)}</strong> <span class="submission-meta">${unitHtml(q.unit)}</span></td>
                <td>${q.result.n}</td>
                <td>${escapeHtml(measureParts(q.result.mean, q.result.u_expanded).value)}</td>
                <td>${format(q.result.s)}</td>
                <td>${format(q.result.u_a)}</td>
                <td>${format(q.result.u_b)}</td>
                <td>${format(q.result.u_c)}</td>
                <td>${escapeHtml(measureParts(q.result.mean, q.result.u_expanded).u ?? num(q.result.u_expanded))}</td>
              </tr>`,
            )
            .join("")}
        </tbody>
      </table>
    </div>`;
}

export function derivedBlockMarkup(derived, heading = "Mensurandos") {
  if (!derived.length) return "";
  const uTag = derived.some((d) => hasUncertainty(d) && d.u_expanded > 0) ? ` <span class="submission-meta">± ${U_LABEL}</span>` : "";
  return `
    ${heading ? `<h3>${escapeHtml(heading)}${uTag}</h3>` : uTag ? `<p>${uTag}</p>` : ""}
    <div class="metrics">
      ${derived
        .map(
          (d) => `
          <div class="metric">
            <div class="metric-label">${symbolHtml(d.symbol)}${d.unit ? ` (${unitHtml(d.unit)})` : ""}</div>
            <div class="metric-value metric-text">${escapeHtml(measureText(d.value, hasUncertainty(d) ? d.u_expanded : null))}</div>
            <div class="submission-meta">${escapeHtml(d.formula)}</div>
          </div>`,
        )
        .join("")}
    </div>`;
}

function pointResultsMarkup(pointResults) {
  if (!pointResults.length) return "";
  const n = Math.max(0, ...pointResults.map((p) => p.values.length));
  const headers = pointResults
    .map((p) => `<th>${symbolHtml(p.symbol)} <span class="submission-meta">${unitHtml(p.unit)}</span></th>`)
    .join("");
  const rows = Array.from({ length: n }, (_, i) => {
    const cell = (p) => {
      const value = p.values[i];
      if (value == null) return "";
      const u = p.u_expanded?.[i];
      if (Array.isArray(p.u_expanded) && u == null && Number.isFinite(value)) return `${measureText(value, null)} ± ?`;
      return measureText(value, u);
    };
    const cells = pointResults.map((p) => `<td>${cell(p)}</td>`).join("");
    return `<tr><td>${i + 1}</td>${cells}</tr>`;
  }).join("");
  return `
    <h3>Por corrida${pointResults.some((p) => p.u_expanded?.some((u) => u > 0)) ? ` <span class="submission-meta">± ${U_LABEL}</span>` : ""}</h3>
    <div class="data-table-wrap">
      <table class="data-table">
        <thead><tr><th>#</th>${headers}</tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>`;
}

function aggregatesMarkup(aggregates) {
  if (!aggregates.length) return "";
  const valueText = (a) => {
    if (!Number.isFinite(a.value)) return '<span class="error-inline">—</span>';
    if (!hasUncertainty(a)) return measureText(a.value, null);
    if ("u_expanded" in a && a.u_expanded == null) return `${measureText(a.value, null)} ± ?`;
    return measureText(a.value, a.u_expanded);
  };
  const rows = aggregates
    .map(
      (a) =>
        `<tr><td>${symbolHtml(a.symbol)}</td><td>${inlineMathHtml(a.name)}</td>` +
        `<td>${valueText(a)} <span class="submission-meta">${unitHtml(a.unit)}</span></td></tr>`,
    )
    .join("");
  return `
    <h3>Mensurandos agregados</h3>
    <div class="data-table-wrap">
      <table class="data-table">
        <thead><tr><th>Símbolo</th><th>Nombre</th><th>Valor${aggregates.some((a) => hasUncertainty(a) && a.u_expanded > 0) ? ` ± ${U_LABEL}` : ""}</th></tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>`;
}

export function formAnalysisMarkup(analysis, pairs) {
  const sections = analysisSections(analysis);
  if (sections.length === 1) return singleAnalysisMarkup(analysis, pairs);
  const [shared, ...parts] = sections;
  const sharedQuantities = shared.analysis.quantities ?? [];
  const sharedHasData =
    (shared.analysis.quantities?.length ?? 0) + (shared.analysis.derived?.length ?? 0) > 0;
  return [...(sharedHasData ? [shared] : []), ...parts]
    .map(
      (s) => `
      <section class="analysis-part">
        <h3 class="analysis-part-title">${escapeHtml(s.title)}</h3>
        ${singleAnalysisMarkup(s.analysis, pairs, s === shared ? sharedQuantities : [...sharedQuantities, ...(s.analysis.quantities ?? [])])}
      </section>`,
    )
    .join("") + (sharedHasData ? "" : renderWarnings(shared.analysis.warnings ?? []));
}

function singleAnalysisMarkup(analysis, pairs, measured = analysis.quantities ?? []) {
  const quantities = analysis.quantities ?? [];
  const derived = analysis.derived ?? [];
  const quantitiesTable = quantitiesTableMarkup(quantities);
  const derivedBlock = derivedBlockMarkup(derived);

  if (analysis.regression) {
    return `
      <h3>Ajuste lineal</h3>
      ${regressionMarkup(analysis.regression)}
      ${derivedBlock}
      ${pointResultsMarkup([...(analysis.intermediates ?? []), ...(analysis.point_results ?? [])])}
      ${aggregatesMarkup(analysis.aggregates ?? [])}
      ${renderWarnings(analysis.warnings ?? [])}
    `;
  }

  const scatters = analysis.scatters ?? [];
  if (scatters.length) {
    const title = scatters.length > 1 ? "Curvas (puntos sin ajuste)" : "Curva (puntos sin ajuste)";
    const blocks = scatters
      .map((s) => {
        const heading = scatters.length > 1
          ? `<h4>${escapeHtml(s.y_label)} vs ${escapeHtml(s.x_label)}${s.x_log ? " (x log)" : ""}</h4>`
          : "";
        return `${heading}${scatterMarkup(s)}`;
      })
      .join("");
    const quantitiesSection = quantities.length
      ? `<h3>Incertidumbres por magnitud</h3>${quantitiesTable}`
      : "";
    return `
      <h3>${title}</h3>
      ${blocks}
      ${pointResultsMarkup(analysis.intermediates ?? [])}
      ${quantitiesSection}
      ${derivedBlock}
      ${measuredVsTheoreticalMarkup(measured, derived, pairs)}
      ${renderWarnings(analysis.warnings ?? [])}
    `;
  }

  const determinationBlocks = (analysis.determinations ?? [])
    .map(
      (det) => `
        <section class="operator-result panel">
          <h4>${escapeHtml(det.label)}</h4>
          ${quantitiesTableMarkup(det.quantities ?? [])}
          ${derivedBlockMarkup(det.derived ?? [], "")}
          ${measuredVsTheoreticalMarkup([...measured, ...(det.quantities ?? [])], det.derived ?? [], pairs)}
        </section>`,
    )
    .join("");

  return `
    <h3>Incertidumbres por magnitud</h3>
    ${quantities.length || !determinationBlocks ? quantitiesTable : ""}
    ${determinationBlocks}
    ${derivedBlock}
    ${measuredVsTheoreticalMarkup(measured, derived, pairs)}
    ${renderWarnings(analysis.warnings ?? [])}
  `;
}

function studentResultsFormMarkup(submission, definition, isTeacher = false) {
  const finalAggregates = (definition?.aggregates ?? []).filter((a) => a.is_final);
  const measurands = [
    ...expandDeterminationResults(definition, (definition?.results ?? []).filter((r) => r.is_final)),
    ...finalAggregates,
  ];
  if (!measurands.length) return "";
  const archived = submission.course_active === false;
  const locked = (submission.results_visible_to_student || archived) && !isTeacher;
  const saved = new Map((submission.student_results ?? []).map((s) => [s.symbol, s]));
  const rows = measurands
    .map((m) => {
      const s = saved.get(m.symbol);
      const v = s ? escapeHtml(String(s.value)) : "";
      const u = s && s.u_expanded != null ? escapeHtml(String(s.u_expanded)) : "";
      const dis = locked ? "disabled" : "";
      const uCell = hasUncertainty(m)
        ? `<td><input class="student-u" data-symbol="${escapeHtml(m.symbol)}" type="number" step="any" value="${u}" ${dis} placeholder="U" /></td>`
        : `<td class="submission-meta">sin U</td>`;
      return `
        <tr>
          <td class="directory-primary"><strong>${symbolHtml(m.determination ? m.base : m.symbol)}</strong> <span class="submission-meta">${inlineMathHtml(m.name)}${m.unit ? ` (${unitHtml(m.unit)})` : ""}</span></td>
          <td><input class="student-value" data-symbol="${escapeHtml(m.symbol)}" type="number" step="any" value="${v}" ${dis} placeholder="valor" /></td>
          ${uCell}
        </tr>`;
    })
    .join("");
  const title = isTeacher ? "Resultado final entregado" : "Resultado final";
  const helpText = isTeacher
    ? "Cargá o corregí el valor final que el alumno entregó (por ejemplo, en papel la semana siguiente)."
    : archived
      ? "El curso fue archivado; tu resultado final quedó congelado."
      : locked
      ? "El docente habilitó los resultados; tu resultado final quedó congelado."
      : "Opcional: ingresá tu valor y tu U (podés hacerlo ahora o el docente lo carga más adelante). Editable hasta que el docente habilite los resultados.";
  return `
    <form class="student-results-form detail-form">
      <h3>${title}</h3>
      <p class="submission-meta">${helpText}</p>
      <div class="data-table-wrap">
        <table class="data-table">
          <thead><tr><th>Mensurando</th><th>Valor</th><th>${U_LABEL}</th></tr></thead>
          <tbody>${rows}</tbody>
        </table>
      </div>
      ${pointResultsEntryMarkup(submission, definition, saved, locked)}
      <span class="student-results-status submission-meta"></span>
      ${locked ? "" : `<div class="detail-actions"><button type="submit">Guardar</button></div>`}
    </form>
  `;
}

function pointResultsEntryMarkup(submission, definition, saved, locked) {
  const pointResults = definition?.point_results ?? [];
  const idx = (submission.measurements ?? []).map((m) => m.point_index ?? 0);
  const n = idx.length ? Math.max(...idx) + 1 : 0;
  if (!pointResults.length || n <= 0) return "";
  const dis = locked ? "disabled" : "";
  const headCells = pointResults
    .map((p) => `<th>${symbolHtml(p.symbol)}${p.unit ? ` <span class="submission-meta">(${unitHtml(p.unit)})</span>` : ""}</th>`)
    .join("");
  const bodyRows = Array.from({ length: n }, (_, k) => {
    const cells = pointResults
      .map((p) => {
        const sym = `${p.symbol}#${k}`;
        const s = saved.get(sym);
        const v = s ? escapeHtml(String(s.value)) : "";
        return `<td><input class="student-value" data-symbol="${escapeHtml(sym)}" type="number" step="any" value="${v}" ${dis} placeholder="valor" /></td>`;
      })
      .join("");
    return `<tr><td class="directory-primary">Corrida ${k + 1}</td>${cells}</tr>`;
  }).join("");
  return `
    <p class="submission-meta">Tus cálculos por corrida (se comparan con el valor automático de cada punto):</p>
    <div class="data-table-wrap">
      <table class="data-table">
        <thead><tr><th>Corrida</th>${headCells}</tr></thead>
        <tbody>${bodyRows}</tbody>
      </table>
    </div>`;
}

async function saveStudentResults(event, submissionId) {
  event.preventDefault();
  const form = event.currentTarget;
  const results = [];
  form.querySelectorAll(".student-value").forEach((input) => {
    const value = input.value.trim();
    if (value === "") return;
    const symbol = input.dataset.symbol;
    const uInput = form.querySelector(`.student-u[data-symbol="${cssEscape(symbol)}"]`);
    const u = uInput && uInput.value.trim() !== "" ? Number(uInput.value) : null;
    results.push({ symbol, value: Number(value), u_expanded: u });
  });
  try {
    await postJson(`/api/submissions/${submissionId}/student-results`, { results });
    await openSubmissionWorkspace(submissionId);
  } catch (error) {
    const note = form.querySelector(".student-results-status");
    if (note) note.textContent = error.message;
  }
}
