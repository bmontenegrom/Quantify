import { state } from "./state.js";
import { uLabel, definitionExpansion, symbolPart, escapeHtml, symbolHtml, setDisplaySymbols, setResultFormat, inlineMathHtml, unitHtml, format, teacherView, cssEscape, hasUncertainty, analysisSections, determinationsFor, expandDeterminationResults, studentResultsLock, exactNumber } from "./lib.js";
import { postJson } from "./api.js";
import { showError, toastIfAway } from "./toast.js";
import { submissionHeader, teacherCommentMarkup, studentCommentMarkup, editBannerMarkup, renderReviewForm, wireReviewForm, renderSubmissionFiles } from "./submissions.js";
import { reopenAfterSaving, trackWorkspaceTask } from "./submissions.js";
import { measuredVsTheoreticalMarkup, comparisonMarkup, referenceMarkup, pointResultsComparisonMarkup, quantitiesTableMarkup, derivedBlockMarkup, pointResultsMarkup, aggregatesMarkup, pointAppreciationsMarkup } from "./analysis-compare.js";
import { membersEditorMarkup, wireMembersEditor } from "./analysis-members.js";
import { regressionMarkup, scatterMarkup } from "./analysis-plots.js";
export { regressionMarkup, scatterMarkup, derivedBlockMarkup };

const pendingBannerActions = new Set();

function syncBannerButtons(id, root = document) {
  root
    .querySelectorAll(`.edit-banner[data-submission-id="${cssEscape(id)}"] button`)
    .forEach((button) => (button.disabled = pendingBannerActions.has(id)));
}

async function runBannerAction(event, action) {
  const banner = event.currentTarget.closest(".edit-banner");
  const id = banner.dataset.submissionId;
  pendingBannerActions.add(id);
  syncBannerButtons(id);
  try {
    await action(await import("./forms.js"), banner);
  } finally {
    pendingBannerActions.delete(id);
    syncBannerButtons(id);
  }
}

export function renderAnalysis(target, submission, includeReview = false, definition = null, ownDefinition = definition) {
  const pairs = new Map(Object.entries(submission.comparisons ?? {}));
  setDisplaySymbols(submission.display_symbols);
  setResultFormat({ u_sig_figs: submission.u_sig_figs, notation: submission.notation });
  target.classList.remove("detail-empty");

  if (submission.entry_mode === "form") {
    const isTeacher = teacherView(state);
    const studentResults = submission.student_results ?? [];
    const sections = submission.analysis ? analysisSections(submission.analysis) : [];
    let body = "";
    if (submission.analysis) {
      body += formAnalysisMarkup(submission.analysis, pairs);
      if (studentResults.length) {
        const tolerances = { ...(submission.result_tolerances ?? {}) };
        const tolerancesU = { ...(submission.result_tolerances_u ?? {}) };
        for (const r of expandDeterminationResults(definition, definition?.results ?? [])) {
          if (r.base && !r.determination && tolerances[r.base] != null) tolerances[r.symbol] ??= tolerances[r.base];
          if (r.base && !r.determination && tolerancesU[r.base] != null) tolerancesU[r.symbol] ??= tolerancesU[r.base];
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
            analysis,
            tolerancesU,
          );
          for (const [k, det] of (analysis.determinations ?? []).entries()) {
            const suffix = `#${k + 1}`;
            const own = new Set((det.derived ?? []).map((d) => d.symbol));
            const mine = studentResults
              .filter((s) => s.symbol.endsWith(suffix) && own.has(s.symbol.slice(0, -suffix.length)))
              .map((s) => ({ ...s, symbol: s.symbol.slice(0, -suffix.length) }));
            if (mine.length) {
              body += comparisonMarkup(det.derived ?? [], mine, tolerances, title ? `${title} — ${det.label}` : det.label, analysis, tolerancesU);
            }
          }
          body += pointResultsComparisonMarkup(analysis, studentResults, title);
        }
      }
    } else {
      body += `<p class="submission-meta">El docente todavía no habilitó los resultados de esta entrega.</p>`;
    }
    body += referenceMarkup(submission.references);
    body += measurementMetaMarkup(submission, ownDefinition);
    body += studentResultsFormMarkup(submission, definition, isTeacher);
    target.innerHTML = `
      ${submissionHeader(submission)}
      ${teacherCommentMarkup(submission)}
      ${studentCommentMarkup(submission)}
      ${!isTeacher ? editBannerMarkup(submission) : ""}
      ${body}
      <section class="panel submission-files-box hidden"></section>
      ${includeReview ? renderReviewForm(submission) : ""}
      ${includeReview ? membersEditorMarkup(submission) : ""}
    `;
    syncBannerButtons(submission.id, target);
    target
      .querySelector(".edit-submission-btn")
      ?.addEventListener("click", (event) => {
        runBannerAction(event, ({ startEditSubmission }, banner) => startEditSubmission(submission, banner)).catch(showError);
      });
    target
      .querySelector(".cancel-submission-btn")
      ?.addEventListener("click", (event) => {
        trackWorkspaceTask(submission.id, runBannerAction(event, ({ cancelSubmission }, banner) => cancelSubmission(submission, banner)).catch(showError));
      });
    wireReviewForm(target.querySelector(".review-form"), submission, definition);
    const studentForm = target.querySelector(".student-results-form");
    const studentLocked = Boolean(studentResultsLock(submission));
    if (studentForm && (isTeacher || !studentLocked)) {
      studentForm.addEventListener("submit", (event) => saveStudentResults(event, submission.id));
    }
    wireMembersEditor(target, submission.id);
    renderSubmissionFiles(target.querySelector(".submission-files-box"), submission);
    return;
  }

  const analysis = submission.analysis;
  target.innerHTML = `
    ${submissionHeader(submission)}
    ${teacherCommentMarkup(submission)}
    ${studentCommentMarkup(submission)}
    ${analysis ? csvAnalysisMarkup(analysis) : `<p class="submission-meta">El docente todavía no habilitó los resultados de esta entrega.</p>`}
    ${referenceMarkup(submission.references)}
    <section class="panel submission-files-box hidden"></section>
    ${includeReview ? renderReviewForm(submission) : ""}
  `;
  renderSubmissionFiles(target.querySelector(".submission-files-box"), submission);

  wireReviewForm(target.querySelector(".review-form"), submission);
}

function csvAnalysisMarkup(analysis) {
  const regression = analysis.regression;
  return `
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
  `;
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
  const sections = analysisSections(submission.analysis).map(({ analysis }) => analysis);
  const labelFor = (key) => {
    const [qid, index] = key.split("#");
    const measured = (group) => (group?.quantities ?? []).find((a) => a.quantity_id === qid);
    const determinations = sections.map((analysis) => analysis?.determinations ?? []).find((list) => list.some(measured));
    const q =
      measured(submission.analysis) ??
      (definition?.quantities ?? []).find((d) => d.id === qid) ??
      [...sections, ...(determinations ?? [])].map(measured).find(Boolean);
    const name = q ? `${inlineMathHtml(q.name)} (${symbolHtml(q.symbol)})` : "Magnitud sin nombre";
    if (!/^\d+$/.test(index)) return name;
    const number = Number(index) + 1;
    const d = q && determinationsFor(definition, q.symbol);
    const label = d ? `${d.label.trim()} ${number}` : (determinations?.[number - 1]?.label.trim() ?? number);
    return `${name} — ${escapeHtml(String(label))}`;
  };
  const unitFor = (qid) => unitHtml(definition?.quantities.find((q) => q.id === qid.split("#")[0])?.unit ?? "");
  const blocks = Object.entries(meta)
    .map(([qid, m]) => {
      const discarded = m?.discarded ?? [];
      const bins = m?.bins;
      if (!discarded.length && !bins) return "";
      return `<div class="meta-block">
        <strong>${labelFor(qid)}</strong>${bins ? ` <span class="submission-meta">· ${escapeHtml(String(bins))} intervalos</span>` : ""}
        ${
          discarded.length
            ? `<div class="submission-meta">Puntos descartados (${discarded.length}): ${discarded.map((v) => exactNumber(Number(v).toPrecision(9))).join("; ")} ${unitFor(qid)}</div>`
            : `<div class="submission-meta">Sin puntos descartados.</div>`
        }
      </div>`;
    })
    .filter(Boolean)
    .join("");
  if (!blocks) return "";
  return `<section class="panel meta-panel"><h4>Depuración de series</h4>${blocks}</section>`;
}

export function formAnalysisMarkup(analysis, pairs) {
  const sections = analysisSections(analysis);
  if (sections.length === 1) return singleAnalysisMarkup(analysis, pairs);
  const [shared, ...parts] = sections;
  const sharedQuantities = shared.analysis.quantities ?? [];
  const sharedMeasured = new Set(sharedQuantities.map((q) => q.symbol));
  const sharedDerived = shared.analysis.derived ?? [];
  const sharedTheoretical = new Set(sharedDerived.map((d) => d.symbol));
  const theoretical = (s) =>
    (s.theoretical ?? [...sharedDerived, ...(s.analysis.derived ?? [])]).filter(
      (d) => !(sharedTheoretical.has(d.symbol) && sharedMeasured.has(pairs.get(d.symbol)?.with)),
    );
  const sharedHasData =
    (shared.analysis.quantities?.length ?? 0) + (shared.analysis.derived?.length ?? 0) > 0;
  return [...(sharedHasData ? [shared] : []), ...parts]
    .map(
      (s) => `
      <section class="analysis-part">
        <h3 class="analysis-part-title">${escapeHtml(s.title)}</h3>
        ${s === shared ? singleAnalysisMarkup(s.analysis, pairs) : singleAnalysisMarkup(s.analysis, pairs, s.measured ?? [...sharedQuantities, ...(s.analysis.quantities ?? [])], theoretical(s))}
      </section>`,
    )
    .join("") + (sharedHasData ? "" : renderWarnings(shared.analysis.warnings ?? []));
}

function singleAnalysisMarkup(analysis, pairs, measured = analysis.quantities ?? [], theoretical = analysis.derived ?? []) {
  const compatibility = analysis.compatibility ?? {};
  const quantities = analysis.quantities ?? [];
  const derived = analysis.derived ?? [];
  const quantitiesTable = quantitiesTableMarkup(quantities, analysis);
  const derivedBlock = derivedBlockMarkup(derived, undefined, analysis);

  if (analysis.regression) {
    return `
      <h3>Ajuste lineal</h3>
      ${regressionMarkup(analysis.regression, analysis)}
      ${pointAppreciationsMarkup(analysis.point_appreciations)}
      ${derivedBlock}
      ${pointResultsMarkup([...(analysis.intermediates ?? []), ...(analysis.point_results ?? [])], analysis)}
      ${aggregatesMarkup(analysis.aggregates ?? [], analysis)}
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
      ${pointAppreciationsMarkup(analysis.point_appreciations)}
      ${pointResultsMarkup(analysis.intermediates ?? [], analysis)}
      ${quantitiesSection}
      ${derivedBlock}
      ${measuredVsTheoreticalMarkup(measured, theoretical, pairs, analysis, compatibility)}
      ${renderWarnings(analysis.warnings ?? [])}
    `;
  }

  const determinationBlocks = (analysis.determinations ?? [])
    .map(
      (det, k) => `
        <section class="operator-result panel">
          <h4>${escapeHtml(det.label)}</h4>
          ${quantitiesTableMarkup(det.quantities ?? [], analysis)}
          ${derivedBlockMarkup(det.derived ?? [], "", analysis)}
          ${measuredVsTheoreticalMarkup([...measured, ...(det.quantities ?? [])], det.derived ?? [], pairs, analysis, compatibility, `#${k + 1}`)}
        </section>`,
    )
    .join("");

  return `
    <h3>Incertidumbres por magnitud</h3>
    ${quantities.length || !determinationBlocks ? quantitiesTable : ""}
    ${determinationBlocks}
    ${derivedBlock}
    ${measuredVsTheoreticalMarkup(measured, theoretical, pairs, analysis, compatibility)}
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
  const lockReason = isTeacher ? null : studentResultsLock(submission);
  const locked = Boolean(lockReason);
  const saved = new Map((submission.student_results ?? []).map((s) => [s.symbol, s]));
  const labelFor = (m) => uLabel(definitionExpansion(definition, symbolPart(definition, m.base ?? m.symbol)));
  const ks = new Set(measurands.filter(hasUncertainty).map(labelFor));
  const rows = measurands
    .map((m) => {
      const s = saved.get(m.symbol);
      const v = s ? escapeHtml(String(s.value)) : "";
      const u = s && s.u_expanded != null ? escapeHtml(String(s.u_expanded)) : "";
      const dis = locked ? "disabled" : "";
      const uCell = hasUncertainty(m)
        ? `<td><input class="student-u" data-symbol="${escapeHtml(m.symbol)}" type="number" step="any" value="${u}" ${dis} placeholder="U" />${ks.size > 1 ? ` <span class="submission-meta">${labelFor(m)}</span>` : ""}</td>`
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
    : lockReason
      ? escapeHtml(lockReason)
      : "Opcional: ingresá tu valor y tu U (podés hacerlo ahora o el docente lo carga más adelante). Editable hasta que el docente habilite los resultados.";
  return `
    <form class="student-results-form detail-form">
      <h3>${title}</h3>
      <p class="submission-meta" data-pdf-skip>${helpText}</p>
      <div class="data-table-wrap">
        <table class="data-table">
          <thead><tr><th>Mensurando</th><th>Valor</th><th>${ks.size > 1 ? "U" : labelFor(measurands.find(hasUncertainty) ?? {})}</th></tr></thead>
          <tbody>${rows}</tbody>
        </table>
      </div>
      ${pointResultsEntryMarkup(submission, definition, saved, locked)}
      <span class="student-results-status submission-meta" data-pdf-skip></span>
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

function saveStudentResults(event, submissionId) {
  event.preventDefault();
  return trackWorkspaceTask(submissionId, postStudentResults(event.currentTarget, submissionId));
}

async function postStudentResults(form, submissionId) {
  const { side } = state;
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
  } catch (error) {
    const message = `No se guardaron los resultados: ${error.message}`;
    form.querySelector(".student-results-status").textContent = message;
    toastIfAway("submissions", message);
    return;
  }
  await reopenAfterSaving(submissionId, side, "Resultados guardados");
}
