import { state } from "./state.js";
import { canReview, nuText, nuEffHtml, hasUncertainty, inlineMathHtml, uLabel, escapeHtml, symbolHtml, unitHtml, measureText, measureParts, plainMeasureText, format, num, pct, compareResults, compareMeasuredVsTheoretical } from "./lib.js";

export const nuEff = (nu, expansion) =>
  expansion?.confidence != null ? nuEffHtml(nu, "ν") : canReview(state.user) ? nuEffHtml(nu) : "";

const TAILS_TEXT = { dos: "dos colas", mayor: "una cola (medido mayor)", menor: "una cola (medido menor)" };

function verdictCellFor(verdict, pass = "✓", fail = "✗") {
  if (verdict === "pass") return `<td class="verdict-pass">${pass}</td>`;
  if (verdict === "fail") return `<td class="verdict-fail">${fail}</td>`;
  return `<td class="verdict-none">—</td>`;
}

function compatibilityNote(tests) {
  const tails = [...new Set(tests.map((c) => TAILS_TEXT[c.tails] ?? TAILS_TEXT.dos))].join(" / ");
  const normal = tests.some((c) => !("nu" in c)) ? "; ν indefinido: crítico de la normal" : "";
  return `<p class="submission-meta compatibility-note">α = ${escapeHtml(format(tests[0].alpha))} %, ${tails}; t = Δ/√(u₁² + u₂²)${normal}</p>`;
}

export function measuredVsTheoreticalMarkup(quantities, derived, pairs, expansion, compatibility = {}, suffix = "") {
  const rows = compareMeasuredVsTheoretical(quantities, derived, pairs, canReview(state.user) ? compatibility : {}, suffix);
  if (!rows.length) return "";
  const tests = rows.map((r) => r.compatibility).filter(Boolean);
  const critical = (c) => (c.tails === "menor" ? -c.critical : c.critical);
  const uTag = rows.some((r) => r.exp.u > 0 || r.teo.u > 0) ? ` (± ${uLabel(expansion)})` : "";
  return `
    <h3>Medido vs teórico (automático)</h3>
    <p class="submission-meta">Cada magnitud medida comparada con el valor teórico que calcula el programa (con su U propagada).</p>
    <div class="data-table-wrap">
      <table class="data-table compare-table measured-vs-theoretical">
        <thead>
          <tr>
            <th>Magnitud</th><th>Medido${uTag}</th><th>Teórico${uTag}</th>
            <th>Δ valor</th><th>Δ valor (%)</th><th>Δ U</th><th>Δ U (%)</th>
            ${tests.length ? "<th>t / crítico</th><th>Veredicto</th>" : ""}
          </tr>
        </thead>
        <tbody>
          ${rows
            .map(
              (r) => `
            <tr>
              <td class="directory-primary"><strong>${symbolHtml(r.symbol)}</strong> <span class="submission-meta">${unitHtml(r.unit)}</span></td>
              <td>${escapeHtml(measureText(r.exp.value, r.exp.u))}</td>
              <td>${escapeHtml(measureText(r.teo.value, r.teo.u))}</td>
              <td>${num(r.dValue)}</td>
              <td>${pct(r.dValuePct)}</td>
              <td>${num(r.dU)}</td>
              <td>${pct(r.dUPct)}</td>
              ${!tests.length ? "" : r.compatibility ? `<td>${num(r.compatibility.statistic)} / ${num(critical(r.compatibility))}</td>${verdictCellFor(r.compatibility.compatible ? "pass" : "fail", "✓ compatibles", "✗ no compatibles")}` : "<td>—</td><td class=\"verdict-none\">—</td>"}
            </tr>`,
            )
            .join("")}
        </tbody>
      </table>
    </div>
    ${tests.length ? compatibilityNote(tests) : ""}
  `;
}

const LEVEL_TEXT = { curso: "curso", grupo: "grupo", subgrupo: "subgrupo" };

export function referenceMarkup(references = {}) {
  const entries = Object.entries(references ?? {});
  if (!entries.length) return "";
  const rows = entries.flatMap(([, r]) => [r.app, r.student]).filter(Boolean);
  const tests = rows.map((r) => r.compatibility).filter(Boolean);
  const critical = (c) => (c.tails === "menor" ? -c.critical : c.critical);
  const cells = (r, row, text) => {
    if (!row) return "<td>—</td><td>—</td><td>—</td><td class=\"verdict-none\">—</td>";
    const c = row.compatibility;
    const shown = row.has_uncertainty && row.u_expanded == null ? `${text(row.value, null)} ± ?` : text(row.value, row.u_expanded);
    return `<td>${escapeHtml(shown)}</td><td>${pct(row.deviation_pct)}</td>${
      c ? `<td>${num(c.statistic)} / ${num(critical(c))}</td>${verdictCellFor(c.compatible ? "pass" : "fail", "✓ compatibles", "✗ no compatibles")}` : "<td>—</td><td class=\"verdict-none\">—</td>"
    }`;
  };
  return `
    <h3>Valor de referencia</h3>
    <div class="data-table-wrap">
      <table class="data-table compare-table reference-compare">
        <thead>
          <tr><th rowspan="2">Resultado</th><th rowspan="2">Referencia ± U (k)</th><th colspan="4">App</th><th colspan="4">Alumno</th></tr>
          <tr><th>Valor ± U</th><th>Apartamiento</th><th>t / crítico</th><th>Veredicto</th><th>Valor ± U</th><th>Apartamiento</th><th>t / crítico</th><th>Veredicto</th></tr>
        </thead>
        <tbody>
          ${entries
            .map(
              ([symbol, r]) => `
            <tr>
              <td class="directory-primary"><strong>${symbolHtml(symbol)}</strong>${r.averaged ? ' <span class="submission-meta">(promedio)</span>' : ""}</td>
              <td>${escapeHtml(plainMeasureText(r.value, r.u_expanded))}${r.u_expanded > 0 ? ` (k = ${escapeHtml(format(r.k))})` : ""} <span class="submission-meta">${LEVEL_TEXT[r.level] ?? escapeHtml(r.level)}</span></td>
              ${cells(r, r.app, measureText)}
              ${cells(r, r.student, plainMeasureText)}
            </tr>`,
            )
            .join("")}
        </tbody>
      </table>
    </div>
    ${tests.length ? compatibilityNote(tests) : ""}
  `;
}

function partSuffix(title) {
  return title ? ` — ${escapeHtml(title)}` : "";
}

export function comparisonMarkup(autoDerived, studentResults, tolerances = {}, title = null, expansion, tolerancesU = {}) {
  const rows = compareResults(autoDerived, studentResults, tolerances, tolerancesU);
  if (!rows.length) return "";
  const uTag = rows.some((r) => r.hasUncertainty && (r.auto.u > 0 || r.student?.u > 0)) ? ` (± ${uLabel(expansion)})` : "";
  const hasVerdicts = rows.some((r) => r.verdict != null);
  const hasVerdictsU = rows.some((r) => r.verdictU != null);
  return `
    <h3>Comparación: tus cálculos vs automático${partSuffix(title)}</h3>
    <div class="data-table-wrap">
      <table class="data-table compare-table">
        <thead>
          <tr>
            <th>Mensurando</th><th>Automático${uTag}</th><th>Tus cálculos${uTag}</th>
            <th>Δ valor</th><th>Δ valor (%)</th><th>Δ U</th><th>Δ U (%)</th>
            ${hasVerdicts ? "<th>Veredicto</th>" : ""}
            ${hasVerdictsU ? "<th>Veredicto U</th>" : ""}
          </tr>
        </thead>
        <tbody>
          ${rows
            .map(
              (r) => `
            <tr>
              <td class="directory-primary"><strong>${symbolHtml(r.symbol)}</strong> <span class="submission-meta">${unitHtml(r.unit)}</span></td>
              <td>${escapeHtml(measureText(r.auto.value, r.hasUncertainty ? r.auto.u : null))}${r.hasUncertainty && r.auto.u > 0 ? nuEff(r.auto.nu, expansion) : ""}</td>
              <td>${r.student ? escapeHtml(plainMeasureText(r.student.value, r.hasUncertainty ? r.student.u : null)) : "—"}</td>
              <td>${num(r.dValue)}</td>
              <td>${pct(r.dValuePct)}</td>
              <td>${num(r.dU)}</td>
              <td>${pct(r.dUPct)}</td>
              ${hasVerdicts ? verdictCellFor(r.verdict) : ""}
              ${hasVerdictsU ? verdictCellFor(r.verdictU) : ""}
            </tr>`,
            )
            .join("")}
        </tbody>
      </table>
    </div>
  `;
}

export function pointResultsComparisonMarkup(analysis, studentResults, title = null) {
  const pointResults = analysis.point_results ?? [];
  if (!pointResults.length) return "";
  const byStudent = new Map((studentResults ?? []).map((s) => [s.symbol, s]));
  const n = Math.max(0, ...pointResults.map((p) => p.values.length));
  const hasAny = pointResults.some((p) => p.values.some((_, k) => byStudent.has(`${p.symbol}#${k}`)));
  if (!hasAny) return "";
  const num = (v) => (v == null || !Number.isFinite(v) ? "—" : escapeHtml(format(v)));
  const headCells = pointResults
    .map((p) => `<th>${symbolHtml(p.symbol)} auto${p.u_expanded?.some((u) => u > 0) ? ` (± ${uLabel(analysis)})` : ""}</th><th>tuyo</th><th>Δ %</th>`)
    .join("");
  const rows = Array.from({ length: n }, (_, k) => {
    const cells = pointResults
      .map((p) => {
        const auto = p.values[k];
        const s = byStudent.get(`${p.symbol}#${k}`);
        const sv = s ? s.value : null;
        const pct = sv != null && auto != null && auto !== 0 ? ((sv - auto) / auto) * 100 : null;
        const u = p.u_expanded?.[k];
        const missingU = Array.isArray(p.u_expanded) && (u == null || !Number.isFinite(u));
        const autoText =
          auto == null || !Number.isFinite(auto) ? "—" : missingU ? escapeHtml(`${measureText(auto, null)} ± ?`) : `${escapeHtml(measureText(auto, u))}${u > 0 ? nuEff(p.nu?.[k], analysis) : ""}`;
        const studentText = sv == null ? "—" : escapeHtml(plainMeasureText(sv, null));
        return `<td>${autoText}</td><td>${studentText}</td><td>${pct == null ? "—" : `${num(pct)} %`}</td>`;
      })
      .join("");
    return `<tr><td class="directory-primary">Corrida ${k + 1}</td>${cells}</tr>`;
  }).join("");
  return `
    <h3>Comparación por corrida: tus cálculos vs automático${partSuffix(title)}</h3>
    <div class="data-table-wrap">
      <table class="data-table compare-table">
        <thead><tr><th>Corrida</th>${headCells}</tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>`;
}

export function pointAppreciationsMarkup(appreciations) {
  const entries = Object.entries(appreciations ?? {});
  if (!entries.length) return "";
  return `<p class="submission-meta">Apreciación ingresada: ${entries
    .map(([symbol, a]) => `${symbolHtml(symbol)} ${format(a.value)} ${unitHtml(a.unit)}`)
    .join(" · ")}</p>`;
}

export function quantitiesTableMarkup(quantities, expansion) {
  if (!quantities.length) return `<p class="submission-meta">Sin magnitudes cargadas.</p>`;
  const showNu = (expansion?.confidence != null || canReview(state.user)) && quantities.some((q) => q.result && "nu" in q.result);
  return `
    <div class="data-table-wrap">
      <table class="data-table">
        <thead>
          <tr><th>Magnitud</th><th>n</th><th>media</th><th>s</th><th>u_A</th><th>u_B</th><th>u_c</th><th>${uLabel(expansion)}</th>${showNu ? "<th>ν</th>" : ""}</tr>
        </thead>
        <tbody>
          ${quantities
            .map(
              (q) => `
              <tr>
                <td class="directory-primary"><strong>${symbolHtml(q.symbol)}</strong> <span class="submission-meta">${unitHtml(q.unit)}${q.appreciation ? ` · apreciación ingresada ${format(q.appreciation.value)} ${unitHtml(q.appreciation.unit)}` : ""}</span></td>
                <td>${q.result.n}</td>
                <td>${escapeHtml(measureParts(q.result.mean, q.result.u_expanded).value)}</td>
                <td>${format(q.result.s)}</td>
                <td>${format(q.result.u_a)}</td>
                <td>${format(q.result.u_b)}</td>
                <td>${format(q.result.u_c)}</td>
                <td>${escapeHtml(measureParts(q.result.mean, q.result.u_expanded).u ?? "—")}</td>
                ${showNu ? `<td>${nuText(q.result.nu) ?? ""}</td>` : ""}
              </tr>`,
            )
            .join("")}
        </tbody>
      </table>
    </div>`;
}

export function derivedBlockMarkup(derived, heading = "Mensurandos", expansion) {
  if (!derived.length) return "";
  const uTag = derived.some((d) => hasUncertainty(d) && d.u_expanded > 0) ? ` <span class="submission-meta">± ${uLabel(expansion)}</span>` : "";
  return `
    ${heading ? `<h3>${escapeHtml(heading)}${uTag}</h3>` : uTag ? `<p>${uTag}</p>` : ""}
    <div class="metrics">
      ${derived
        .map(
          (d) => `
          <div class="metric">
            <div class="metric-label">${symbolHtml(d.symbol)}${d.unit ? ` (${unitHtml(d.unit)})` : ""}</div>
            <div class="metric-value metric-text">${escapeHtml(measureText(d.value, hasUncertainty(d) ? d.u_expanded : null))}${hasUncertainty(d) && d.u_expanded > 0 ? nuEff(d.nu, expansion) : ""}</div>
            <div class="submission-meta">${escapeHtml(d.formula)}</div>
          </div>`,
        )
        .join("")}
    </div>`;
}

export function pointResultsMarkup(pointResults, expansion) {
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
      return `${measureText(value, u)}${u > 0 ? nuEff(p.nu?.[i], expansion) : ""}`;
    };
    const cells = pointResults.map((p) => `<td>${cell(p)}</td>`).join("");
    return `<tr><td>${i + 1}</td>${cells}</tr>`;
  }).join("");
  return `
    <h3>Por corrida${pointResults.some((p) => p.u_expanded?.some((u) => u > 0)) ? ` <span class="submission-meta">± ${uLabel(expansion)}</span>` : ""}</h3>
    <div class="data-table-wrap">
      <table class="data-table">
        <thead><tr><th>#</th>${headers}</tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>`;
}

export function aggregatesMarkup(aggregates, expansion) {
  if (!aggregates.length) return "";
  const valueText = (a) => {
    if (!Number.isFinite(a.value)) return '<span class="error-inline">—</span>';
    if (!hasUncertainty(a)) return measureText(a.value, null);
    if ("u_expanded" in a && a.u_expanded == null) return `${measureText(a.value, null)} ± ?`;
    return `${measureText(a.value, a.u_expanded)}${a.u_expanded > 0 ? nuEff(a.nu, expansion) : ""}`;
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
        <thead><tr><th>Símbolo</th><th>Nombre</th><th>Valor${aggregates.some((a) => hasUncertainty(a) && a.u_expanded > 0) ? ` ± ${uLabel(expansion)}` : ""}</th></tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>`;
}
