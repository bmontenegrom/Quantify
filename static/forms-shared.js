import { state } from "./state.js";
import { escapeHtml, unitHtml, unitText, compatibleInstruments, POINT_KINDS, seriesPart, hasUncertainty, exactNumber, kOf, expandDeterminationResults, toDeclared, unitNow, withPreviousUnits } from "./lib.js";

export function formPracticeVersion(practiceId) {
  const definition = state.practiceForm?.definition;
  return definition?.practice_id === practiceId ? definition.current_version ?? null : null;
}

export function definitionSections(definition) {
  if (!definition?.sections?.length) return null;
  const sections = definition.sections.map((s) => ({
    id: s.part_id ?? undefined,
    title: s.title,
    help_text: s.help_text,
    symbols: s.quantities,
    results: s.results,
  }));
  const pointBased = POINT_KINDS.includes(definition.analysis_kind);
  const seriesSymbols = new Set(
    pointBased ? definition.quantities.filter((q) => q.per_point && !q.is_given).map((q) => q.symbol) : [],
  );
  const seriesId = seriesPartId(definition, seriesSymbols);
  if (seriesId) sections.push({ id: seriesId, series: true });
  return sections;
}

function seriesPartId(definition, seriesSymbols) {
  const chosen = seriesPart(definition);
  if (chosen) return chosen.id;
  return definition.sections.find((s) => s.part_id && s.quantities.some((q) => seriesSymbols.has(q)))?.part_id;
}

export function definitionParts(definition) {
  const finals = new Set((definition?.results ?? []).filter((r) => r.is_final).map((r) => r.symbol));
  const used = new Set(
    (definition?.sections ?? [])
      .filter((s) => s.part_id && (s.quantities.length || s.results.some((r) => finals.has(r))))
      .map((s) => s.part_id),
  );
  const series = seriesPart(definition);
  if (series && (definition?.quantities ?? []).some((q) => q.per_point && !q.is_given)) used.add(series.id);
  return (definition?.parts ?? []).filter((p) => used.has(p.id)).map((p) => ({ id: p.id, label: p.title }));
}

export function columnSections(definition, sections) {
  const columns = new Set(definition.quantities.filter((q) => q.per_point && !q.is_given).map((q) => q.symbol));
  const shared = new Set(definition.quantities.filter((q) => !q.per_point || q.is_given).map((q) => q.symbol));
  return sections.filter(
    (sec) =>
      !sec.series &&
      (sec.symbols ?? []).some((s) => columns.has(s)) &&
      !sec.symbols.some((s) => shared.has(s)),
  );
}

export function formHelpHtml(text, attrs = "") {
  return text ? `<p class="form-help"${attrs}>${escapeHtml(text)}</p>` : "";
}

export function partHelpHtml(definition) {
  const tabs = new Set(definitionParts(definition).map((p) => p.id));
  return (definition.parts ?? [])
    .filter((p) => tabs.has(p.id))
    .map((p) => formHelpHtml(p.help_text, ` data-section="${escapeHtml(p.id)}"`))
    .join("");
}

export function groupBySections(items, sections) {
  const used = new Set();
  const grouped = sections.map((sec) => {
    const rows = (sec.symbols ?? [])
      .map((sym) => items.find((q) => q.symbol === sym))
      .filter(Boolean);
    rows.forEach((q) => used.add(q.id));
    return { sec, rows };
  });
  const rest = items.filter((q) => !used.has(q.id));
  return { grouped, rest };
}

export function inputUnits(symbol, unit, definition = state.practiceForm?.definition) {
  const units = definition?.resolved?.input_units?.[symbol];
  return units?.length ? units : [{ label: unit ?? "", factor: 1, offset: 0 }];
}

export function quantityUnits(q) {
  return inputUnits(q.symbol, q.unit);
}

function unitFields(definition) {
  const finals = expandDeterminationResults(definition, (definition.results ?? []).filter((r) => r.is_final));
  return [
    ...finals.map((r) => ({ id: r.symbol, symbol: r.base ?? r.symbol, unit: r.unit })),
    ...definition.quantities.map((q) => ({ id: q.id, symbol: q.symbol, unit: q.unit, slots: q.slot_count })),
  ];
}

export function definitionUnits(definition) {
  return Object.fromEntries([
    ...(definition.point_results ?? []).map((p) => [p.symbol, [{ label: p.unit ?? "", factor: 1, offset: 0 }]]),
    ...unitFields(definition).map(({ id, symbol, unit }) => [id, inputUnits(symbol, unit, definition)]),
  ]);
}

export function offerPreviousUnits(definition, draft) {
  if (!draft?.inputUnits) return;
  const offered = ((definition.resolved ??= {}).input_units ??= {});
  for (const { id, symbol, unit, slots } of unitFields(definition)) {
    if (!slots) offered[symbol] = withPreviousUnits(draft, id, inputUnits(symbol, unit, definition));
  }
}

export function unitSelectHtml(units, { text = true } = {}) {
  if (units.length <= 1) return text ? `<span class="replica-unit">${unitHtml(units[0]?.label ?? "")}</span>` : "";
  const options = units
    .map(
      (u, i) =>
        `<option value="${i}" data-factor="${u.factor}" data-offset="${u.offset}"${i === 0 ? " selected" : ""}>${escapeHtml(unitText(u.label))}</option>`,
    )
    .join("");
  return `<select class="unit-select" title="Unidad">${options}</select>`;
}

export function unitConversion(wrap) {
  const option = wrap?.querySelector(".unit-select")?.selectedOptions[0];
  return option
    ? { factor: Number(option.dataset.factor), offset: Number(option.dataset.offset) }
    : { factor: 1, offset: 0 };
}

export function toDeclaredUnit(raw, wrap, options) {
  return toDeclared(raw, unitConversion(wrap), options);
}

export function fromDeclaredUnit(value, { factor, offset }, { uncertainty = false } = {}) {
  const shift = uncertainty ? 0 : offset;
  const exact = (Number(value) - shift) / factor;
  const noise = (2e-14 * (Math.abs(value) + Math.abs(shift))) / Math.abs(factor);
  if (Math.abs(exact) <= noise) return 0;
  for (let digits = 1; digits < 15; digits++) {
    const rounded = Number(exact.toPrecision(digits));
    if (Math.abs(rounded - exact) <= noise) return rounded;
  }
  return Number(exact.toPrecision(15));
}

const UNIT_WRAPS = ".replica-input-wrap, .replica, .series-cell";

function keyedUnitSelects(container) {
  const seen = new Map();
  return [...container.querySelectorAll(".unit-select")].map((select) => {
    const wrap = select.closest(UNIT_WRAPS);
    const holder = select.closest("[data-quantity-id], [data-symbol]") ?? wrap?.querySelector("[data-quantity-id]");
    const id = holder?.dataset.quantityId ?? holder?.dataset.symbol ?? "";
    const kind = `${id}|${wrap?.querySelector('[class$="-u"]') ? "u" : "v"}`;
    const n = seen.get(kind) ?? 0;
    seen.set(kind, n + 1);
    const inputs = [...(wrap?.querySelectorAll('input[type="number"]') ?? [])].filter((input) => input.value.trim() !== "");
    return { id, kind, key: `${kind}|${n}`, select, wrap, inputs };
  });
}

export function writtenUnits(container) {
  const out = {};
  for (const { id, select, inputs } of keyedUnitSelects(container)) {
    if (!inputs.length) continue;
    const operator = select.closest("[data-operator-index]")?.dataset.operatorIndex;
    const place = operator == null ? id : `${id}#${operator}`;
    const unit = select.selectedOptions[0].textContent;
    out[place] = place in out && out[place] !== unit ? null : unit;
  }
  return out;
}

export function unitChoices(container) {
  return Object.fromEntries(
    keyedUnitSelects(container)
      .filter(({ select }) => select.selectedIndex > 0)
      .map(({ key, select }) => [key, select.selectedOptions[0].textContent]),
  );
}

export function restoreUnitChoices(container, draft, now) {
  if (!draft?.inputUnits) return;
  const fields = keyedUnitSelects(container);
  const written = ({ inputs }) => inputs.some((input) => input.dataset.keptDefault == null);
  for (const field of fields) {
    const { id, kind, select, wrap, inputs } = field;
    const before = draft.inputUnits[id];
    const declared = unitNow(before, now[id]);
    if (!declared || !wrap) continue;
    const beside = () => (inputs.length ? null : fields.find((other) => other.id === id && other.kind !== kind && written(other)));
    const source = declared.index === 0 || written(field) ? field : beside();
    if (!source) continue;
    const picked = draft.units?.[source.key];
    const { index } = (picked && unitNow(before, now[id], picked)) || declared;
    if (declared.index === 0 && index === 0) continue;
    select.selectedIndex = index;
    const conversion = unitConversion(wrap);
    inputs.forEach((input) => {
      input.value = fromDeclaredUnit(input.value, conversion, { uncertainty: [...input.classList].some((c) => c.endsWith("-u")) });
    });
    select.dispatchEvent(new Event("input", { bubbles: true }));
  }
}

export function isFixedGiven(q) {
  return q.is_given && q.fixed && q.default_value != null;
}

export function fixedGivenHtml(q, legend) {
  const u = hasUncertainty(q) ? q.default_u : null;
  const text = `${exactNumber(q.default_value, u)}${u != null ? ` ± ${exactNumber(u)} (k = ${exactNumber(kOf(q.given_k))})` : ""}`;
  return `
    <fieldset class="measurement-row measurement-row--given" data-quantity-id="${escapeHtml(q.id)}" data-is-given="1"
      data-fixed-value="${escapeHtml(String(q.default_value))}" data-fixed-u="${u ?? ""}">
      <legend>${legend}</legend>
      <p class="fixed-given">${escapeHtml(text)}${q.unit ? ` ${unitHtml(q.unit)}` : ""}</p>
    </fieldset>`;
}

export function givenValueInputHtml(q, inputClass = "measure-given-value") {
  const n = Number(q.slot_count);
  const attrs = q.slot_count ? `min="1" max="${n}" step="1"` : `step="any"`;
  const placeholder = q.slot_count ? `ranura 1 a ${n}` : "valor";
  const value = q.default_value != null ? ` value="${escapeHtml(String(q.default_value))}"` : "";
  return `<input class="${inputClass}" type="number" ${attrs} placeholder="${placeholder}"${value} />`;
}

export function renderReplicaInput(units, defaultValue = null) {
  const value = defaultValue != null ? ` value="${escapeHtml(String(defaultValue))}"` : "";
  return `
    <div class="replica">
      <input class="measure-value" type="number" step="any" placeholder="valor"${value} />
      ${unitSelectHtml(units)}
      <button type="button" class="remove-replica" title="Quitar">✕</button>
    </div>
  `;
}

export function populateScaleOptions(row) {
  const instrumentId = row.querySelector(".measure-instrument").value;
  const scaleSelect = row.querySelector(".measure-scale");
  const instrument = state.practiceForm?.instruments.find((i) => i.id === instrumentId);
  const scales = instrument?.scales ?? [];
  scaleSelect.innerHTML = [`<option value="">— sin escala —</option>`]
    .concat(scales.map((s) => `<option value="${escapeHtml(s.id)}">${escapeHtml(s.label)} (${escapeHtml(s.unit)})</option>`))
    .join("");
  if (scales.length === 1) scaleSelect.value = scales[0].id;
  syncAppreciationField(row);
}

function scaleAppreciation(scale) {
  return scale.appreciation > 0 ? scale.appreciation : scale.step;
}

export function appreciationField(scale, value) {
  if (scale?.b_model !== "apreciacion") return null;
  const raw = String(value ?? "").trim();
  const fallback = scaleAppreciation(scale);
  return { unit: scale.unit, placeholder: fallback, value: raw === "" ? fallback : Number(raw) };
}

export function appreciationPayload(scale, raw) {
  if (scale?.b_model !== "apreciacion") return null;
  const text = String(raw ?? "").trim();
  const n = Number(text);
  return text !== "" && Number.isFinite(n) && n !== scaleAppreciation(scale) ? n : null;
}

export function appreciationValidity(raw, hasReadings) {
  const text = String(raw ?? "").trim();
  return hasReadings && text !== "" && Number(text) <= 0 ? "La apreciación tiene que ser un número mayor que 0." : "";
}

export function selectedScale(selectors) {
  const instrumentId = selectors.querySelector(".measure-instrument")?.value;
  const scaleId = selectors.querySelector(".measure-scale")?.value;
  const instrument = state.practiceForm?.instruments.find((i) => i.id === instrumentId);
  return instrument?.scales?.find((s) => s.id === scaleId) ?? null;
}

export function syncAppreciationField(el) {
  const selectors = el.matches(".measure-selectors") ? el : el.querySelector(".measure-selectors");
  if (!selectors) return;
  const scale = selectedScale(selectors);
  const current = selectors.querySelector(".measure-appreciation-field");
  const field = selectors.closest(".operator-quantity") ? null : appreciationField(scale, "");
  if (current?.dataset.scaleId === scale?.id && field) return;
  if (current) {
    selectors.dataset.typedAppreciations = rememberTyped(
      selectors.dataset.typedAppreciations,
      current.dataset.scaleId,
      current.querySelector(".measure-appreciation").value,
    );
    current.remove();
  }
  if (!field) return;
  selectors.insertAdjacentHTML(
    "beforeend",
    `<label class="measure-appreciation-field" data-scale-id="${escapeHtml(scale.id)}">Apreciación (${unitHtml(field.unit)}) <input type="number" step="any" class="measure-appreciation" placeholder="${escapeHtml(String(field.placeholder ?? ""))}" value="${escapeHtml(String(field.value ?? ""))}" /></label>`,
  );
  const typed = typedFor(selectors.dataset.typedAppreciations, scale.id);
  if (typed != null) selectors.querySelector(".measure-appreciation").value = typed;
}

export function rememberTyped(memory, scaleId, value) {
  return JSON.stringify({ ...JSON.parse(memory || "{}"), [scaleId]: value });
}

export function typedFor(memory, scaleId) {
  return JSON.parse(memory || "{}")[scaleId] ?? null;
}

export function savedAppreciation(saved, scale) {
  return saved.scale_id === scale?.id && saved.appreciation_unit === scale?.unit ? saved.appreciation ?? null : null;
}

export function instrumentSelectorsHtml(instruments, q, preselectChrono = false) {
  const options = compatibleInstruments(instruments, q.quantity);
  const preferred = preselectChrono ? options.find((i) => /cron[oó]metro/i.test(i.name)) ?? options[0] : null;
  const instrumentOptions = [`<option value="">— sin instrumento —</option>`]
    .concat(options.map((i) => `<option value="${escapeHtml(i.id)}"${preferred && i.id === preferred.id ? " selected" : ""}>${escapeHtml(i.name)}</option>`))
    .join("");
  return `
    <div class="measure-selectors">
      <select class="measure-instrument" title="Instrumento" aria-label="Instrumento">${instrumentOptions}</select>
      <select class="measure-scale" title="Escala" aria-label="Escala"><option value="">sin escala</option></select>
    </div>`;
}

export function wireInstrumentSelectors(root) {
  root.querySelectorAll(".measure-selectors").forEach((selectors) => {
    selectors.querySelector(".measure-instrument").addEventListener("change", () => populateScaleOptions(selectors));
    selectors.querySelector(".measure-scale").addEventListener("change", () => syncAppreciationField(selectors));
    populateScaleOptions(selectors);
  });
}

export function lostAppreciationNote(e) {
  if (e.appreciation == null) return null;
  const original = `${exactNumber(e.appreciation)} ${e.appreciation_unit ?? ""}`.trim();
  return `Tu apreciación anterior (${original}) no se recuperó porque la escala cambió. Revisala antes de guardar.`;
}

export function retiredInstrumentNote(instruments, e) {
  if (!e.instrument_id) return null;
  const instrument = instruments.find((i) => i.id === e.instrument_id);
  if (!instrument) {
    return "El instrumento con el que cargaste esta medición ya no está disponible en el curso para esta magnitud. Elegí otro: si la guardás sin instrumento, no se suma su incertidumbre.";
  }
  const scales = instrument.scales ?? [];
  if (e.scale_id && !scales.some((s) => s.id === e.scale_id)) {
    if (scales.length === 0) {
      return "El instrumento ya no tiene escalas: la medición se guarda sin escala y no se suma su incertidumbre.";
    }
    if (scales.length === 1) {
      return "La escala con la que cargaste esta medición ya no está en el instrumento; se eligió la única que queda. Revisá que sea la que usaste.";
    }
    return "La escala con la que cargaste esta medición ya no está en el instrumento. Elegí otra: si la guardás sin escala, no se suma su incertidumbre.";
  }
  return null;
}

export function replicaInputHtml(quantityId, k) {
  return `<input class="series-replica" type="number" step="any" data-quantity-id="${escapeHtml(quantityId)}" placeholder="valor ${k + 1}" />`;
}

export function cellReplicaValues(cell, { incomplete = false } = {}) {
  return [...cell.querySelectorAll(".series-replica")]
    .map((input) => input.value.trim())
    .filter((raw) => incomplete || raw !== "")
    .map((raw) => (raw === "" ? NaN : toDeclaredUnit(raw, cell)));
}
