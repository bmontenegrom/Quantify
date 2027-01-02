
export function escapeHtml(value) {
  return String(value ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#039;");
}

export function subgroupLabel(number, name) {
  return name ? `${escapeHtml(number)} · ${escapeHtml(name)}` : `Subgrupo ${escapeHtml(number)}`;
}

export function inheritedReference(references, resultId, groupId = null, subgroupNumber = null) {
  if (groupId == null) return null;
  const at = (g, n) => references.find((r) => r.result_id === resultId && (r.group_id ?? null) === g && (r.subgroup_number ?? null) === n);
  return (subgroupNumber != null ? at(groupId, null) : null) ?? at(null, null) ?? null;
}

export function referenceNumber(input, label) {
  const text = input.value.trim();
  if (input.validity?.badInput) throw new Error(`${label}: no es un número válido`);
  if (text === "") return null;
  const n = Number(text);
  if (!Number.isFinite(n)) throw new Error(`${label}: no es un número válido`);
  return n;
}

export function mergeDefinitions(draft, published) {
  const results = [...(draft.results ?? [])];
  for (const r of published.results ?? []) if (!results.some((d) => d.id === r.id)) results.push(r);
  return { results, display_symbols: { ...published.display_symbols, ...draft.display_symbols } };
}

export function distribute(members, subgroupCount, current) {
  const counts = new Map(Array.from({ length: subgroupCount }, (_, i) => [i + 1, 0]));
  for (const member of members) {
    const n = current(member.id);
    if (n != null && counts.has(n)) counts.set(n, counts.get(n) + 1);
  }
  const moves = new Map();
  const unassigned = members
    .filter((member) => current(member.id) == null)
    .sort((a, b) => a.display_name.localeCompare(b.display_name, "es"));
  for (const member of unassigned) {
    const [target] = [...counts.entries()].sort(([na, ca], [nb, cb]) => ca - cb || na - nb)[0] ?? [];
    if (target == null) break;
    moves.set(member.id, target);
    counts.set(target, counts.get(target) + 1);
  }
  return moves;
}

const GREEK_NAMES = { rho: "ρ", gamma: "γ", mu: "μ", phi: "φ", tau: "τ", omega: "ω" };
const GREEK_PREFIX = new RegExp(`^(${Object.keys(GREEK_NAMES).join("|")})(?=_|\\d|$)`);

const SYMBOL_SUBSCRIPT =
  /([A-Za-zα-ω])(?:_([\p{L}\p{N}/]+(?:_[\p{L}\p{N}/]+)*)|(\d+(?:\/\d+)?(?:_[\p{L}\p{N}/]+)*))/gu;
const NAME_SUBSCRIPT = /([A-Za-zα-ω])(?:_([\p{L}\p{N}/]{1,2})(?![\p{L}\p{N}])|(\d+(?:\/\d+)?))/gu;

function subscriptHtml(escaped, pattern) {
  return escaped.replace(pattern, (_, base, sub, digits) => {
    const parts = (sub ?? digits).split("_");
    const text = parts.map((s) => (s.length <= 2 ? s.toUpperCase() : s)).join(",");
    return `${base}<sub>${text}</sub>`;
  });
}

let displaySymbols = new Map();

export function setDisplaySymbols(symbols) {
  displaySymbols = new Map(Object.entries(symbols ?? {}));
}

export function symbolHtml(value) {
  const raw = String(value);
  return formatSymbolHtml(displaySymbols.get(raw) ?? raw);
}

export function formatSymbolHtml(value) {
  return subscriptHtml(
    escapeHtml(String(value)).replace(GREEK_PREFIX, (name) => GREEK_NAMES[name]),
    SYMBOL_SUBSCRIPT,
  );
}

export function inlineMathHtml(value) {
  return subscriptHtml(escapeHtml(value), NAME_SUBSCRIPT).replace(/\^(-?\d+)/g, "<sup>$1</sup>");
}

export function unitHtml(value) {
  return escapeHtml(value)
    .replace(/\^(-?\d+)/g, "<sup>$1</sup>")
    .replace(/([A-Za-zµΩ]+)(-?\d+)/g, "$1<sup>$2</sup>");
}

const SUPERSCRIPTS = { "-": "⁻", 0: "⁰", 1: "¹", 2: "²", 3: "³", 4: "⁴", 5: "⁵", 6: "⁶", 7: "⁷", 8: "⁸", 9: "⁹" };

const sup = (digits) => [...digits].map((c) => SUPERSCRIPTS[c]).join("");

export function unitText(value) {
  return String(value ?? "")
    .replace(/\^(-?\d+)/g, (_, d) => sup(d))
    .replace(/([A-Za-zµΩ]+)(-?\d+)/g, (_, base, d) => base + sup(d));
}

const LOOKALIKES = new Map([
  ...Object.entries(SUPERSCRIPTS).map(([plain, raised]) => [raised, plain]),
  ["\u2212", "-"], ["\u00ba", "\u00b0"], ["\u03bc", "\u00b5"], ["\u2126", "\u03a9"],
]);

export function unitKey(value) {
  const plain = [...String(value ?? "").trim()].map((c) => LOOKALIKES.get(c) ?? c).join("");
  return unitText(plain.replace(/°\s+C/g, "°C").replace(/%\s+m[/]v/g, "%m/v"))
    .replace(/[\s.·⋅∙•*×]+/g, "·")
    .replace(/·?[/]·?/g, "/");
}

export function nearly(a, b, scale = 0) {
  return Math.abs(a - b) <= 1e-9 * Math.max(Math.abs(a), Math.abs(b), Math.abs(scale));
}

export function toDeclared(value, { factor, offset }, { uncertainty = false } = {}) {
  return Number((Number(value) * factor + (uncertainty ? 0 : offset)).toPrecision(15));
}

export function unitNow(before, now, label = before?.[0]?.label) {
  const named = (units, text) => units?.find((u) => unitKey(u.label) === unitKey(text));
  const unit = named(before, label);
  const shared = unit && [unit, ...before].find((u) => named(now, u.label));
  if (!shared) return null;
  const twin = named(now, shared.label);
  const scale = twin.factor / shared.factor;
  const factor = unit.factor * scale;
  const offset = twin.offset + (unit.offset - shared.offset) * scale;
  const index = now.findIndex((u) => nearly(u.factor, factor) && nearly(u.offset, offset, twin.offset));
  return { ...(index < 0 ? { label: unit.label, factor, offset } : now[index]), index };
}

export function withPreviousUnits(draft, id, now) {
  const before = draft?.inputUnits?.[id];
  if (!before) return now;
  const picked = Object.entries(draft.units ?? {}).filter(([key]) => key.startsWith(`${id}|`));
  const units = [...now];
  for (const label of [before[0].label, ...picked.map(([, unit]) => unit)]) {
    const unit = unitNow(before, units, label);
    if (unit?.index === -1) units.push({ label: unit.label, factor: unit.factor, offset: unit.offset });
  }
  return units;
}

export function sameValue(value, units, current, now) {
  if (value == null || current == null) return value === current;
  const unit = unitNow(units, now);
  return unit != null && nearly(toDeclared(value, unit), current, unit.offset);
}

export function unitChangeNote({ from, unit, values, u }, to, column = "") {
  const numbers = values.map((v) => exactNumber(v));
  const last = numbers.pop();
  const list = numbers.length ? `${numbers.join("; ")} y ${last}` : last;
  const written = [list, u == null ? "" : `± ${exactNumber(u)}`, unitText(unit)].filter(Boolean).join(" ");
  const [before, now] = [unitText(from), unitText(to)];
  let change = `Tu docente cambió la unidad de ${before} a ${now}. `;
  if (unitKey(from) === unitKey(to)) change = "";
  else if (!before) change = `Tu docente cambió la unidad: antes no tenía y ahora es ${now}. `;
  else if (!now) change = "Tu docente quitó la unidad. ";
  const text = `${change}Habías escrito ${written}.`;
  return column ? `${column}: ${text[0].toLowerCase()}${text.slice(1)}` : text;
}

export function draftInUnits(draft, now) {
  if (!draft?.inputUnits) return draft;
  const converter = (id) => {
    const before = draft.inputUnits[id];
    const unit = unitNow(before, now[id]);
    const convert = (options) => (v) => (v == null || !unit?.index ? v : toDeclared(v, unit, options));
    return { before, unit, lost: before && !unit && { lost: before }, value: convert(), u: convert({ uncertainty: true }) };
  };
  return {
    ...draft,
    measurements: (draft.measurements ?? []).map((m) => {
      const { before, unit, lost, value, u } = converter(m.quantity_id);
      return {
        ...m,
        ...lost,
        values: m.values?.map(value),
        point_replicas: m.point_replicas?.map((reps) => reps.map(value)),
        operator_replicas: m.operator_replicas?.map((reps) => reps.map(value)),
        given_u: u(m.given_u),
        ...("default_value" in m && {
          default_value: value(m.default_value),
          ...(before && { before: { default_value: m.default_value, units: before } }),
        }),
      };
    }),
    finalResults: (draft.finalResults ?? []).map((r) => {
      const { lost, value, u } = converter(draft.inputUnits[r.symbol] ? r.symbol : r.symbol.split("#")[0]);
      return { ...r, ...lost, value: value(r.value), u_expanded: u(r.u_expanded) };
    }),
  };
}

export function cssEscape(value) {
  if (typeof window !== "undefined" && window.CSS?.escape) {
    return window.CSS.escape(String(value));
  }
  return String(value).replaceAll('"', '\\"');
}

const decimalsOf = (x) => {
  const text = String(x);
  return /e/.test(text) ? 0 : (text.split(".")[1] ?? "").length;
};

export function exactNumber(value, uncertainty = null) {
  const v = Number(value);
  if (v !== 0 && (Math.abs(v) >= 1e6 || Math.abs(v) < 1e-4)) {
    const [mantissa, exponent] = v.toExponential().split("e");
    return `${mantissa.replace(".", ",")} × 10${sup(String(Number(exponent)))}`;
  }
  const places = uncertainty == null ? 0 : decimalsOf(uncertainty);
  return (decimalsOf(v) < places ? v.toFixed(places) : String(v)).replace(".", ",");
}

export const kOf = (k) => (Number.isFinite(k) ? k : 2);

export function nuText(nu) {
  if (nu === undefined || nu === "NaN") return null;
  if (nu === null || nu > 1e5) return "∞";
  return Number.isFinite(nu) ? String(Math.floor(nu + 1e-9)) : null;
}

export function nuEffHtml(nu, label = "ν_eff") {
  const text = nuText(nu);
  return text == null ? "" : ` <span class="submission-meta nu-eff">${label} = ${text}</span>`;
}

export function uLabel(expansion) {
  return expansion?.confidence != null ? `U (t, ${exactNumber(expansion.confidence)} %)` : `U (k = ${exactNumber(kOf(expansion?.k))})`;
}

export function definitionExpansion(definition, partId = null) {
  const part = partId ? (definition?.parts ?? []).find((p) => p.id === partId) : null;
  const expansion = part?.expansion ?? definition?.expansion;
  return expansion?.mode === "t" ? { k: 2, confidence: expansion.confidence } : { k: kOf(expansion?.k) };
}

export function formSnapshot(form) {
  return form ? [...form.elements].filter((field) => field.name && !field.validity?.badInput).map((field) => [field.name, field.type === "checkbox" ? field.checked : field.value]) : [];
}

export function restoreSnapshot(form, snapshot) {
  for (const [name, value] of snapshot) {
    const field = [...(form?.elements ?? [])].find((item) => item.name === name);
    if (!field) continue;
    if (field.tagName === "SELECT" && ![...field.options].some((option) => option.value === value)) continue;
    if (typeof value === "boolean") field.checked = value;
    else field.value = value;
  }
}

export function clearChoice(select) {
  select.selectedIndex = -1;
  select.required = true;
}

function restoreTyped(form, typed) {
  const values = new Map(typed);
  const gone = [...form.elements].filter(
    (field) => field.tagName === "SELECT" && !field.disabled && values.has(field.name) && ![...field.options].some((option) => option.value === values.get(field.name)),
  );
  const restored = gone.every((select) => values.get(select.name) === "");
  if (restored) restoreSnapshot(form, typed);
  gone.forEach(clearChoice);
  return restored;
}

export function edited(field) {
  if (field.type === "checkbox") return field.checked !== field.defaultChecked;
  if (field.tagName === "SELECT") return !field.selectedOptions[0]?.defaultSelected;
  return field.value !== field.defaultValue;
}

export function unsavedFields(form) {
  const unsaved = new Set([...(form?.elements ?? [])].filter((field) => edited(field) && !(field.tagName === "SELECT" && field.disabled)).map((field) => field.name));
  return formSnapshot(form).filter(([name]) => unsaved.has(name));
}

const instituteOf = (el) => el.closest("[data-institute-id]")?.dataset.instituteId;

function keyed(root, selector, keyOf) {
  const seen = new Map();
  return new Map(
    [...root.querySelectorAll(selector)].map((el) => {
      const key = JSON.stringify(keyOf(el));
      seen.set(key, (seen.get(key) ?? 0) + 1);
      return [`${key}#${seen.get(key)}`, el];
    }),
  );
}

const keyedForms = (root) => keyed(root, "form", (form) => [form.getAttribute("id"), { ...form.dataset }, instituteOf(form)]);
const keyedPanels = (root) => keyed(root, "details:is([data-add-panel], [data-institute-id])", (panel) => [panel.dataset.addPanel, instituteOf(panel)]);
const looseFields = (root) =>
  keyed(root, 'input[type="date"], select[multiple]', (field) => [field.form?.getAttribute("id"), { ...field.dataset }]);
const keyOf = (map, el) => [...map].find(([, item]) => item === el)?.[0];
const notRestorable = (field) => field.files?.length > 0 || Boolean(field.validity?.badInput);

function focusedField(root) {
  const field = document.activeElement;
  if (!root.contains(field) || !field.matches("input, select, textarea")) return () => null;
  const { form, name } = field;
  const loose = name ? null : keyOf(looseFields(root), field);
  if (!name && !loose) return () => null;
  const formKey = form && keyOf(keyedForms(root), form);
  const alike = (scope) => [...scope.querySelectorAll("input, select, textarea")].filter((item) => item.name === name && Boolean(item.form) === Boolean(form));
  const position = name ? alike(form ?? root).indexOf(field) : 0;
  return () => {
    if (field.isConnected) return field;
    if (!name) return looseFields(root).get(loose);
    const scope = form ? keyedForms(root).get(formKey) : root;
    return scope && alike(scope)[position];
  };
}

const EDIT_EVENTS = ["blur", "focusout", "change"];

function withoutEditEvents(draw) {
  const hush = (event) => event.isTrusted && event.stopImmediatePropagation();
  EDIT_EVENTS.forEach((type) => window.addEventListener(type, hush, true));
  try {
    draw();
  } finally {
    EDIT_EVENTS.forEach((type) => window.removeEventListener(type, hush, true));
  }
}

const redrawn = new WeakMap();
const saved = new WeakSet();
const liveForm = (form) => (redrawn.has(form) ? liveForm(redrawn.get(form)) : form);

export function clearSent(form) {
  const live = liveForm(form);
  live?.reset();
  live?.querySelectorAll("option").forEach((option) => (option.defaultSelected = option.selected));
}

export function keepTyped(root, draw, restorable = root) {
  const reset = new Set();
  const forms = [...keyedForms(root)].map(([key, form]) => ({
    key,
    form,
    whole: !saved.has(form) && [...form.elements].some(notRestorable),
    typed: restorable.contains(form) ? unsavedFields(form) : [],
  }));
  const open = [...keyedPanels(root)].filter(([, panel]) => panel.open);
  const loose = [...looseFields(root)]
    .filter(([, field]) => !field.form && (field.multiple || edited(field) || notRestorable(field)))
    .map(([key, field]) => ({ key, field, chosen: field.multiple ? [...field.selectedOptions].map((option) => option.value) : null }));
  const active = document.activeElement;
  const caret = active?.selectionStart ?? null;
  const focused = focusedField(root);
  withoutEditEvents(() => {
    draw();
    const drawn = keyedForms(root);
    for (const { key, form, whole, typed } of forms) {
      const fresh = drawn.get(key);
      if (!fresh || form.isConnected) continue;
      if (whole) {
        const box = (el) => el.closest("[data-keep-whole]") ?? el;
        box(fresh).replaceWith(box(form));
        continue;
      }
      redrawn.set(form, fresh);
      if (!restoreTyped(fresh, typed)) reset.add(key);
    }
    const fields = looseFields(root);
    for (const { key, field, chosen } of loose) {
      const fresh = fields.get(key);
      if (!fresh || field.isConnected) continue;
      if (chosen) for (const option of fresh.options) option.selected = chosen.includes(option.value);
      else fresh.replaceWith(field);
    }
  });
  const drawn = keyedForms(root);
  for (const { key, form, typed } of forms) {
    if (form.isConnected || reset.has(key)) continue;
    for (const [name] of typed) {
      const field = drawn.get(key)?.elements[name];
      if (field?.tagName === "SELECT") field.dispatchEvent(new Event("change", { bubbles: true }));
    }
  }
  const panels = keyedPanels(root);
  for (const [key] of open) panels.get(key)?.setAttribute("open", "");
  const field = focused();
  if (!field || field === document.activeElement) return;
  field.focus({ preventScroll: true });
  if (caret !== null && field.selectionStart !== null) field.setSelectionRange?.(caret, caret);
}

export function markSaved(form, submitted) {
  const live = liveForm(form);
  if (live) saved.add(live);
  for (const field of live?.elements ?? []) {
    if (!(field.name in submitted)) continue;
    const typed = field.value;
    const incomplete = field.validity?.badInput;
    if (field.tagName === "SELECT") {
      for (const option of field.options) option.defaultSelected = option.value === submitted[field.name];
    } else {
      field.defaultValue = submitted[field.name];
    }
    if (!incomplete) field.value = typed;
  }
}

export function redrawSections(workspace, html, keep) {
  const next = document.createElement("div");
  next.innerHTML = html;
  const drawn = [...workspace.children];
  [...next.children].forEach((section, index) => {
    if (!drawn.length) workspace.append(section);
    else if (drawn[index] !== keep) drawn[index].replaceWith(section);
  });
}

export function changedCheckbox(field) {
  return field.checked === field.defaultChecked ? undefined : field.checked;
}

export function format(value) {
  return Number(value).toLocaleString("es-UY", { maximumSignificantDigits: 5, useGrouping: false });
}

export function num(value) {
  return value == null ? "—" : escapeHtml(format(value));
}

export function pct(value) {
  return value == null ? "—" : `${escapeHtml(format(value))} %`;
}

export function formatDate(value) {
  return new Date(value).toLocaleString("es-UY", {
    dateStyle: "short",
    timeStyle: "short",
  });
}

export function groupBy(items, keyFn) {
  return items.reduce((groups, item) => {
    const key = keyFn(item) || "-";
    groups[key] ??= [];
    groups[key].push(item);
    return groups;
  }, {});
}

export function groupByBaseName(items, nameOf = (item) => item.name) {
  const groups = [];
  const byBase = new Map();
  const baseOf = (item) => {
    const name = String(nameOf(item) ?? "");
    const base = name.replace(/ \([^()]*\)$/, "");
    return { name, base: base && base !== name ? base : null };
  };
  const suffixed = new Set(items.map((item) => baseOf(item).base).filter(Boolean));
  for (const item of items) {
    const { name, base: stripped } = baseOf(item);
    const base = stripped ?? (suffixed.has(name) ? name : null);
    if (!base) {
      groups.push({ base: name, members: [item] });
      continue;
    }
    if (!byBase.has(base)) groups.push(byBase.set(base, { base, members: [] }).get(base));
    byBase.get(base).members.push(item);
  }
  return groups.map((g) => (g.members.length === 1 ? { ...g, base: baseOf(g.members[0]).name } : g));
}

export function renderGroupType(value) {
  return value === "recuperacion" ? "Recuperacion" : "Regular";
}

export const WEEKDAYS = ["Lunes", "Martes", "Miércoles", "Jueves", "Viernes", "Sábado", "Domingo"];

const shortTime = (time) => time.replace(/^0(\d)/, "$1");

export function renderGroupSchedule(group) {
  const day = WEEKDAYS[group.weekday - 1] ?? "";
  const hours = [group.start_time, group.end_time].filter(Boolean).map(shortTime).join("–");
  return [day, hours].filter(Boolean).join(" ");
}

export function groupScheduleFields(group = {}) {
  const options = WEEKDAYS.map(
    (name, index) => `<option value="${index + 1}" ${group.weekday === index + 1 ? "selected" : ""}>${name}</option>`,
  ).join("");
  return `
      <label>
        Día
        <select name="weekday">
          <option value="" ${group.weekday ? "" : "selected"}>Sin día</option>
          ${options}
        </select>
      </label>
      <label>
        Inicio
        <input name="start_time" type="time" value="${escapeHtml(group.start_time ?? "")}" />
      </label>
      <label>
        Fin
        <input name="end_time" type="time" value="${escapeHtml(group.end_time ?? "")}" />
      </label>`;
}

export function groupSchedulePayload(payload) {
  return {
    weekday: payload.weekday ? Number(payload.weekday) : null,
    start_time: payload.start_time || null,
    end_time: payload.end_time || null,
  };
}

export function todayUy(now = Date.now()) {
  return new Date(now - 3 * 3600e3).toISOString().slice(0, 10);
}

export function shortDate(iso) {
  const [, month, day] = iso.split("-");
  return `${day}/${month}`;
}

export function longDate(iso) {
  const weekday = WEEKDAYS[(new Date(`${iso}T00:00:00Z`).getUTCDay() + 6) % 7].toLowerCase();
  return `${weekday} ${shortDate(iso)}`;
}

export function dueLabel(due, today = todayUy()) {
  if (!due) return "";
  return today > due ? "Plazo vencido" : `Entrega hasta: ${longDate(due)}`;
}

export function dateToSave(value) {
  if (!value) return null;
  return Number(value.slice(0, 4)) >= 2000 ? value : undefined;
}

export function invitationActionsHtml(inv) {
  const id = escapeHtml(inv.submission_id);
  const accept = inv.late
    ? `<span class="submission-meta">${escapeHtml(inv.late)}</span>`
    : `<button type="button" class="accept-invitation-btn" data-id="${id}">Aceptar</button>`;
  return `
      <div class="invitation-actions">
        ${accept}
        <button type="button" class="decline-invitation-btn btn-secondary" data-id="${id}">Declinar</button>
      </div>`;
}

export function dueGroupId(state, selectedGroupId) {
  return state.editingSubmissionId && state.editingGroupId ? state.editingGroupId : selectedGroupId;
}

export function withDueDate(dueDates, practiceId, dueDate) {
  const next = { ...(dueDates ?? {}) };
  if (dueDate) next[practiceId] = dueDate;
  else delete next[practiceId];
  return next;
}

export const INVALID_DATE = "La fecha no es válida.";

export function onDateCommit(input, save, onInvalid = () => {}) {
  const commit = () => {
    if (input.validity?.badInput || input.value === input.defaultValue) return;
    const date = dateToSave(input.value);
    if (date === undefined) {
      input.value = input.defaultValue;
      onInvalid(INVALID_DATE);
      return;
    }
    input.defaultValue = input.value;
    save(date);
  };
  input.commitDate = commit;
  input.addEventListener("blur", commit);
  input.addEventListener("keydown", (event) => {
    if (event.key !== "Enter") return;
    event.preventDefault();
    commit();
  });
}

export function commitPendingDates(root) {
  root?.querySelectorAll('input[type="date"]').forEach((input) => input.commitDate?.());
}

export function dirtyDates(root, keyOf) {
  const values = new Map();
  root?.querySelectorAll('input[type="date"]').forEach((input) => {
    const key = keyOf(input);
    if (key != null && !input.validity?.badInput && input.value !== input.defaultValue) values.set(key, input.value);
  });
  return values;
}

export function restoreDirtyDates(root, values, keyOf) {
  root?.querySelectorAll('input[type="date"]').forEach((input) => {
    const key = keyOf(input);
    if (key != null && values.has(key)) input.value = values.get(key);
  });
}

export function studentResultsLock(submission) {
  if (submission.course_active === false) return "El curso fue archivado; tu resultado final quedó congelado.";
  if (submission.late) return `${submission.late} Tu resultado final ya no se puede modificar.`;
  if (submission.results_visible_to_student) return "El docente habilitó los resultados; tu resultado final quedó congelado.";
  return null;
}

export function editingLate(state, cachedLate) {
  return state.editingSubmissionId ? Boolean(state.editingLate) : cachedLate;
}

export function lateDraftMessage(message) {
  const late = message.startsWith("El plazo de entrega de esta práctica venció");
  return late && !message.includes("borrador") ? `${message} Lo que cargaste queda guardado como borrador.` : message;
}

export function applyDueLock(button, late, idleText) {
  const wasLate = "dueLocked" in button.dataset;
  if (late) button.dataset.dueLocked = "";
  else delete button.dataset.dueLocked;
  button.disabled = late || "otherDisabled" in button.dataset;
  if (late) button.textContent = "Plazo vencido";
  else if (wasLate) button.textContent = idleText;
}

export function setOtherDisabled(button, disabled) {
  if (disabled) button.dataset.otherDisabled = "";
  else delete button.dataset.otherDisabled;
  button.disabled = disabled || "dueLocked" in button.dataset;
}

export function scalePayload(raw) {
  const num = (key) => (raw[key] !== "" && raw[key] != null ? Number(raw[key]) : null);
  return {
    label: raw.label,
    unit: raw.unit,
    b_model: raw.b_model,
    step: Number(raw.step),
    full_scale: num("full_scale"),
    appreciation: num("appreciation"),
    spec_pct_reading: num("spec_pct_reading"),
    spec_step_coeff: num("spec_step_coeff"),
    spec_fixed: num("spec_fixed"),
    internal_res: num("internal_res"),
    internal_res_u: num("internal_res_u"),
    u_cal_pct: num("u_cal_pct"),
    u_cal_fixed: num("u_cal_fixed"),
  };
}

export function canReview(user) {
  return !!(user && ["docente", "admin"].includes(user.role));
}

export const initialSide = (user) => (user?.teaches ? "teach" : "take");

export const hasBothSides = (user) => Boolean(user?.teaches && user?.takes);

export const teacherView = ({ user, side }) => side === "teach" && canReview(user);

export function studentCourses(academic, studentId) {
  return academic.courses.filter((course) =>
    course.members.some((member) => member.id === studentId),
  );
}

export function openCourses(academic) {
  return (academic?.courses ?? []).filter((course) => course.active !== false);
}

export function allGroups(academic) {
  return academic.courses.flatMap((course) =>
    course.groups.map((group) => ({
      ...group,
      courseId: course.id,
      courseCanManage: course.can_manage,
      courseActive: course.active !== false,
      courseName: course.name,
      courseTerm: course.term,
    })),
  );
}

export function studentGroups(academic, studentId) {
  return academic.courses.flatMap((course) =>
    course.groups
      .filter((group) => group.members.some((member) => member.id === studentId))
      .map((group) => ({ ...group, courseActive: course.active !== false, courseName: course.name, courseTerm: course.term })),
  );
}

const instituteOfCourse = (academic, course) => academic.institutes?.find((institute) => institute.id === course.institute_id);

export function managesInstituteOf(academic, course, userId) {
  return Boolean(instituteOfCourse(academic, course)?.staff.some((person) => person.id === userId && person.manager));
}

export function availableCoursesForStudent(academic, studentId) {
  const currentCourses = new Set(studentCourses(academic, studentId).map((course) => course.id));
  return openCourses(academic).filter(
    (course) =>
      course.can_manage &&
      !currentCourses.has(course.id) &&
      !course.staff?.some((person) => person.id === studentId) &&
      (instituteOfCourse(academic, course)?.can_manage || !managesInstituteOf(academic, course, studentId)),
  );
}

export const enrolledTeachers = (report) => report.rows.flatMap((row) => row.teacher ?? []);

const NAMES_SHOWN = 5;

function nameList(people) {
  const names = people.slice(0, NAMES_SHOWN).map((person) => person.name);
  if (people.length > NAMES_SHOWN) names.push(`${people.length - NAMES_SHOWN} más`);
  return new Intl.ListFormat("es").format(names);
}

export function importQuestion(report, courseName) {
  const teachers = enrolledTeachers(report);
  const managers = teachers.filter((teacher) => teacher.stops_managing);
  const others = teachers.filter((teacher) => !teacher.stops_managing);
  const parts = [];
  if (managers.length === 1) {
    parts.push(`${nameList(managers)} administra el instituto: mientras curse «${courseName}» deja de administrar ese curso, no va a poder editar sus prácticas y otra persona tiene que darle de baja.`);
  } else if (managers.length) {
    parts.push(`${nameList(managers)} administran el instituto: mientras cursen «${courseName}» dejan de administrar ese curso, no van a poder editar sus prácticas y otra persona tiene que darles de baja.`);
  }
  if (others.length === 1) {
    parts.push(`${nameList(others)} tiene una cuenta docente: mientras curse «${courseName}» no va a poder editar las prácticas de este curso.`);
  } else if (others.length) {
    parts.push(`${nameList(others)} tienen cuentas docentes: mientras cursen «${courseName}» no van a poder editar las prácticas de este curso.`);
  }
  return parts.length ? `${parts.join("\n\n")} ¿Seguimos?` : "";
}

export function importedText(report) {
  const count = (status) => report.rows.filter((row) => row.status === status).length;
  const left = [[count("aviso"), "aviso"], [count("error"), "error"]].filter(([n]) => n);
  if (!left.length) return "Inscriptos importados";
  const total = left.reduce((sum, [n]) => sum + n, 0);
  const parts = left.map(([n, kind], index) => `${n}${index ? "" : n === 1 ? " fila" : " filas"} con ${kind}`);
  return `Inscriptos importados. ${total === 1 ? "Quedó" : "Quedaron"} ${parts.join(" y ")}.`;
}

export function availableGroupsForStudent(academic, studentId) {
  const currentGroups = new Set(studentGroups(academic, studentId).map((group) => group.id));
  return studentCourses(academic, studentId).filter((course) => course.active !== false).flatMap((course) =>
    course.groups
      .filter((group) => !currentGroups.has(group.id))
      .map((group) => ({ ...group, courseName: course.name, courseTerm: course.term })),
  );
}

export function availableCourseTeachers(institute, course) {
  const taken = new Set([...course.staff, ...course.members].map((person) => person.id));
  return (institute?.staff ?? []).filter((teacher) => !taken.has(teacher.id));
}

export function studentGradebooks(gradebooks, studentId) {
  return gradebooks
    .map((book) => ({
      course: book.course,
      summary: book.students.find((summary) => summary.student.id === studentId),
    }))
    .filter((item) => item.summary);
}

export function studentTotals(gradebooks, studentId) {
  const books = studentGradebooks(gradebooks, studentId);
  if (books.length === 0) return null;
  return books.reduce(
    (acc, item) => ({
      points: acc.points + item.summary.total_points,
      possible: acc.possible + item.summary.total_possible,
    }),
    { points: 0, possible: 0 },
  );
}

export function allStudents(academic) {
  const direct = academic?.students ?? [];
  if (direct.length > 0) return direct;
  return (academic?.users ?? []).filter((user) => user.role === "estudiante");
}

export const studentAccounts = (academic) => allStudents(academic).filter((person) => person.role === "estudiante");

export function analysisKindLabel(kind) {
  switch (kind) {
    case "estadistico":
      return "Estadístico";
    case "regresion_lineal":
      return "Regresión lineal";
    case "curva":
      return "Curva (sin ajuste)";
    default:
      return "Sin definir";
  }
}

export function compatibleInstruments(instruments, magnitude) {
  const list = instruments ?? [];
  if (!magnitude) return list;
  return list.filter((instrument) => instrument.quantity === magnitude);
}

const resolvedFormat = (rule) => ({ u_sig_figs: rule?.u_sig_figs ?? "auto", notation: rule?.notation ?? "auto" });
let resultFormat = resolvedFormat();

export function setResultFormat(rule) {
  resultFormat = resolvedFormat(rule);
}

const exponentOf = (x) => Number(Math.abs(x).toExponential().split("e")[1]);
const shift = (x, k) => {
  const [mantissa, exponent] = x.toExponential().split("e");
  return Number(`${mantissa}e${Number(exponent) + k}`);
};
const roundAt = (x, d) => Math.sign(x) * shift(Math.round(shift(Math.abs(x), -d)), d) + 0;
const fixed = (x, places) => x.toFixed(Math.min(places, 100)).replace(".", ",");
const times10 = (e) => ` × 10${sup(String(e))}`;

function uFigures(U, setting) {
  if (setting === "1" || setting === "2") return Number(setting);
  return U.toExponential()[0] <= "2" ? 2 : 1;
}

const scientificNoU = (v) => {
  const [mantissa, exponent] = v.toExponential(4).split("e");
  return format(Number(mantissa)) + times10(Number(exponent));
};
const beyondThreshold = (x) => x >= 1e6 || x < 1e-4;

const withoutRule = (x, notation) =>
  notation === "cientifica" || (notation === "auto" && x !== 0 && beyondThreshold(Math.abs(x)))
    ? scientificNoU(x)
    : format(x);
const joined = (parts) => ({ ...parts, text: `${parts.value} ± ${parts.u}` });
const unrounded = (v, U, notation) => joined({ value: withoutRule(v, notation), u: withoutRule(U, notation) });

export function measureParts(value, U, rule = resultFormat) {
  if (value == null) return { value: "—", u: null, text: "—" };
  const v = Number(value);
  const { u_sig_figs, notation } = resolvedFormat(rule);
  if (!Number.isFinite(v)) return { value: format(v), u: null, text: format(v) };
  if (U == null || !Number.isFinite(U) || U <= 0) {
    const text = withoutRule(v, notation);
    return { value: text, u: null, text };
  }
  let n = uFigures(U, u_sig_figs);
  const uRounded = roundAt(U, exponentOf(U) - (n - 1));
  if (u_sig_figs !== "1" && u_sig_figs !== "2" && n === 1 && uRounded.toExponential()[0] === "1") n = 2;
  const d = exponentOf(uRounded) - (n - 1);
  const rounded = roundAt(v, d);
  if (![rounded, uRounded].every(Number.isFinite)) return unrounded(v, U, notation);
  if (rounded !== 0 && exponentOf(rounded) - d + 1 > 15) {
    const decimalU = notation === "decimal" && -d <= 100;
    return joined({
      value: withoutRule(v, notation),
      u: decimalU
        ? fixed(uRounded, Math.max(0, -d))
        : fixed(shift(uRounded, -exponentOf(uRounded)), n - 1) + times10(exponentOf(uRounded)),
    });
  }
  const places = Math.max(0, -d);
  const scientific =
    notation === "cientifica" ||
    places > 100 ||
    Math.max(Math.abs(rounded), uRounded) >= 1e21 ||
    (notation === "auto" && beyondThreshold(Math.max(Math.abs(v), U)));
  if (!scientific) {
    const parts = { value: fixed(rounded, places), u: fixed(uRounded, places) };
    return { ...parts, text: `${parts.value} ± ${parts.u}` };
  }
  const e = exponentOf(Math.max(Math.abs(rounded), uRounded));
  const mantissaPlaces = Math.max(0, e - d);
  const [vScaled, uScaled] = [shift(rounded, -e), shift(uRounded, -e)];
  if (![vScaled, uScaled].every(Number.isFinite)) return unrounded(v, U, notation);
  const mantissa = fixed(vScaled, mantissaPlaces);
  const uMantissa = fixed(uScaled, mantissaPlaces);
  return {
    value: mantissa + times10(e),
    u: uMantissa + times10(e),
    text: `(${mantissa} ± ${uMantissa})${times10(e)}`,
  };
}

export function measureText(value, u) {
  return measureParts(value, u).text;
}

export function plainMeasureText(value, u) {
  return u == null || !Number.isFinite(u) || u <= 0 ? exactNumber(value) : `${exactNumber(value)} ± ${exactNumber(u)}`;
}

export function regressionPlot(points, slope, intercept, { uPoints = [], width = 320, height = 220, pad = 32 } = {}) {
  if (!Array.isArray(points) || points.length < 2) return null;
  const half = (i, axis) => {
    const u = uPoints?.[i]?.[axis];
    return Number.isFinite(u) && u > 0 ? u : 0;
  };
  const xs = points.map((p) => p[0]);
  const ys = points.map((p) => p[1]);
  const dataMinX = Math.min(...xs);
  const dataMaxX = Math.max(...xs);
  const lineYmin = slope * dataMinX + intercept;
  const lineYmax = slope * dataMaxX + intercept;
  const dataMinY = Math.min(...ys, lineYmin, lineYmax);
  const dataMaxY = Math.max(...ys, lineYmin, lineYmax);
  const widen = (lo, hi, axis) => {
    const room = (hi - lo) / 2;
    return [
      Math.max(lo - room, Math.min(lo, ...points.map((p, i) => p[axis] - half(i, axis)))),
      Math.min(hi + room, Math.max(hi, ...points.map((p, i) => p[axis] + half(i, axis)))),
    ];
  };
  const [minX, maxX] = widen(dataMinX, dataMaxX, 0);
  const [minY, maxY] = widen(dataMinY, dataMaxY, 1);
  const spanX = maxX - minX;
  const spanY = maxY - minY;
  if (spanX === 0 || spanY === 0) return null;
  const innerW = width - 2 * pad;
  const innerH = height - 2 * pad;
  const sx = (x) => pad + ((x - minX) / spanX) * innerW;
  const sy = (y) => height - pad - ((y - minY) / spanY) * innerH;
  const clamp = (v, lo, hi) => Math.min(Math.max(v, lo), hi);
  const bx = (px) => clamp(px, pad, width - pad);
  const by = (py) => clamp(py, pad, height - pad);
  return {
    width,
    height,
    pad,
    scatter: points.map((p, i) => {
      const point = { cx: sx(p[0]), cy: sy(p[1]) };
      if (Array.isArray(uPoints?.[i]) && uPoints[i].some((u) => !Number.isFinite(u))) point.noU = true;
      const bar = (lo, hi, fit) => ({ ends: [fit(lo), fit(hi)], clipped: [fit(lo) !== lo, fit(hi) !== hi] });
      const [ux, uy] = [half(i, 0), half(i, 1)];
      if (ux) point.ex = bar(sx(p[0] - ux), sx(p[0] + ux), bx);
      if (uy) point.ey = bar(sy(p[1] - uy), sy(p[1] + uy), by);
      return point;
    }),
    line: { x1: sx(dataMinX), y1: sy(lineYmin), x2: sx(dataMaxX), y2: sy(lineYmax) },
    bounds: { minX, maxX, minY, maxY },
  };
}

export function scatterPlot(points, { width = 320, height = 220, pad = 32, xLog = false } = {}) {
  if (!Array.isArray(points) || points.length < 2) return null;
  if (xLog && points.some((p) => p[0] <= 0)) return null;
  const tx = (x) => (xLog ? Math.log10(x) : x);
  const xs = points.map((p) => tx(p[0]));
  const ys = points.map((p) => p[1]);
  const minX = Math.min(...xs);
  const maxX = Math.max(...xs);
  const minY = Math.min(...ys);
  const maxY = Math.max(...ys);
  const spanX = maxX - minX;
  const spanY = maxY - minY;
  if (spanX === 0 || spanY === 0) return null;
  const innerW = width - 2 * pad;
  const innerH = height - 2 * pad;
  const sx = (x) => pad + ((tx(x) - minX) / spanX) * innerW;
  const sy = (y) => height - pad - ((y - minY) / spanY) * innerH;
  return {
    width,
    height,
    pad,
    xLog,
    scatter: points.map((p) => ({ cx: sx(p[0]), cy: sy(p[1]) })),
    bounds: { minX, maxX, minY, maxY },
  };
}

export function seriesStats(values) {
  const xs = (values ?? []).filter((v) => Number.isFinite(v));
  const n = xs.length;
  if (n === 0) return { n: 0, mean: NaN, std: NaN, stdMean: NaN };
  const mean = xs.reduce((a, b) => a + b, 0) / n;
  if (n < 2) return { n, mean, std: 0, stdMean: 0 };
  const variance = xs.reduce((a, b) => a + (b - mean) ** 2, 0) / (n - 1);
  const std = Math.sqrt(variance);
  return { n, mean, std, stdMean: std / Math.sqrt(n) };
}

export const MAX_BINS = 40;

export function histogramBins(value) {
  if (!Number.isFinite(value) || value < 1) return 0;
  return Math.min(MAX_BINS, Math.round(value));
}

export function histogram(values, bins) {
  const xs = (values ?? []).filter((v) => Number.isFinite(v));
  if (xs.length === 0 || bins < 1) return null;
  const min = Math.min(...xs);
  const max = Math.max(...xs);
  if (min === max) {
    return { min, max, bins: 1, width: 0, counts: [xs.length], edges: [min, max] };
  }
  const width = (max - min) / bins;
  const counts = new Array(bins).fill(0);
  for (const x of xs) {
    let idx = Math.floor((x - min) / width);
    if (idx >= bins) idx = bins - 1;
    if (idx < 0) idx = 0;
    counts[idx] += 1;
  }
  const edges = Array.from({ length: bins + 1 }, (_, i) => min + i * width);
  return { min, max, bins, width, counts, edges };
}

export function normalCurve(mean, std, min, max, steps = 60) {
  if (!(std > 0) || !(max > min)) return [];
  const coef = 1 / (std * Math.sqrt(2 * Math.PI));
  const out = [];
  for (let i = 0; i <= steps; i++) {
    const x = min + ((max - min) * i) / steps;
    const y = coef * Math.exp(-((x - mean) ** 2) / (2 * std * std));
    out.push([x, y]);
  }
  return out;
}

function relPct(b, a) {
  if (b == null || a == null || !Number.isFinite(b) || !Number.isFinite(a) || a === 0) {
    return null;
  }
  return ((b - a) / a) * 100;
}

export const QUANTITY_ROLES = [
  { id: "catedra", label: "Dato de cátedra (valor ± U)", short: "Dato de cátedra", series: false },
  { id: "constante", label: "Dato de cátedra sin incertidumbre / constante", short: "Constante", series: false },
  { id: "unica", label: "Medida única con instrumento", short: "Medida única", series: false },
  { id: "replicas", label: "Medida con réplicas (tipo A)", short: "Con réplicas", series: false },
  { id: "serie", label: "Serie de datos (un valor por punto)", short: "Serie", series: true },
  { id: "serie_replicas", label: "Serie con réplicas por punto", short: "Serie con réplicas", series: true },
];

export function quantityRole(quantity, pointBased) {
  if (quantity.is_given) return quantity.has_uncertainty === false ? "constante" : "catedra";
  if (pointBased && quantity.per_point) {
    return quantity.repeated && quantity.replicas_per_point > 0 ? "serie_replicas" : "serie";
  }
  return quantity.repeated ? "replicas" : "unica";
}

export function roleFlags(role, pointBased, current = {}) {
  const given = role === "catedra" || role === "constante";
  const series = role === "serie" || role === "serie_replicas";
  const wasSerie = !current.is_given && current.per_point && !(current.replicas_per_point > 0);
  return {
    is_given: given,
    has_uncertainty: role !== "constante",
    repeated: given || (role === "serie" && wasSerie) ? Boolean(current.repeated) : role === "replicas" || role === "serie_replicas",
    per_point: series || (!pointBased && (current.per_point ?? true)),
  };
}

export function hasUncertainty(entity) {
  return entity?.has_uncertainty !== false;
}

const GUIDE_STEPS = [
  { id: "datos", title: "Datos", help: "Nombre, descripción y tipo de análisis. Si la práctica va a tener partes, el análisis se elige en cada una en el paso siguiente." },
  { id: "partes", title: "Partes", help: "Cada parte es una pestaña del formulario del alumno, con su propio análisis. Sin partes, el formulario va en una sola pestaña." },
  { id: "secciones", title: "Secciones", help: "Agrupan magnitudes y resultados bajo un título. Una sección sin parte se ve en todas las pestañas (datos compartidos). Cada magnitud y mensurando elige su sección en su tabla, en los pasos siguientes." },
  { id: "magnitudes", title: "Magnitudes", help: "Lo que carga el alumno o da la cátedra. El rol dice cómo se ingresa cada una." },
  { id: "serie", title: "Serie y ejes", help: "Intermedias que se calculan en cada punto, curvas y los ejes del ajuste." },
  { id: "mensurandos", title: "Mensurandos", help: "Lo que se calcula a partir de las magnitudes, con sus fórmulas." },
  { id: "revisar", title: "Revisar y publicar", help: "Resolvé los problemas que queden, probá el borrador con datos de ejemplo y publicá." },
];

export const POINT_KINDS = ["regresion_lineal", "curva"];

export function practiceGuideSteps(definition) {
  const series = POINT_KINDS.includes(definition?.analysis_kind);
  return GUIDE_STEPS.filter((s) => s.id !== "serie" || series);
}

export function guideStepOrNext(definition, step) {
  const steps = practiceGuideSteps(definition);
  const order = GUIDE_STEPS.map((s) => s.id);
  const from = order.indexOf(step);
  return (steps.find((s) => s.id === step) ?? steps.find((s) => order.indexOf(s.id) > from) ?? steps[0]).id;
}

export function seriesPart(definition) {
  return (definition?.parts ?? []).find((p) => p.effective_kind && p.effective_kind !== "estadistico");
}

export function symbolPart(definition, symbol) {
  return definition?.resolved?.symbol_parts?.[symbol] ?? null;
}

export function hasCompatibilityTest(def) {
  const compared = (def?.results ?? []).filter((r) => r.compare_with);
  if (!compared.length) return false;
  if (!def.parts?.length) return def.analysis_kind !== "regresion_lineal";
  return compared.some((r) => {
    const id = symbolPart(def, r.symbol) ?? symbolPart(def, r.compare_with);
    return id == null || def.parts.find((p) => p.id === id)?.effective_kind !== "regresion_lineal";
  });
}

export function determinationsFor(definition, symbol) {
  return definition?.resolved?.determinations?.[symbol] ?? null;
}

export function expandDeterminationResults(definition, results) {
  return results.flatMap((r) => {
    const d = determinationsFor(definition, r.symbol);
    if (!d) return [r];
    const label = d.label.trim();
    const each = Array.from({ length: d.count }, (_, i) => ({
      ...r,
      symbol: `${r.symbol}#${i + 1}`,
      name: `${r.name} — ${label} ${i + 1}`,
      base: r.symbol,
      part: d.scope || null,
      determination: { scope: d.scope, index: i, tabs: d.display === "pestanas" },
    }));
    const average = { ...r, symbol: `${r.symbol}_medio`, name: `${r.name} (promedio)`, base: r.symbol, part: d.scope || null };
    return d.average ? [...each, average] : each;
  });
}

export function exampleMeasurements(definition, { points = 5, replicas = 3, instruments = [] } = {}) {
  const pointBased = POINT_KINDS.includes(definition?.analysis_kind);
  const round = (x) => Number(x.toPrecision(6));
  const series = (n, v) => Array.from({ length: n }, (_, k) => round(v * (1 + 0.01 * (k - (n - 1) / 2))));
  const quantities = definition?.quantities ?? [];
  return quantities.map((q, i) => {
    const base = q.default_value != null && (q.is_given || q.default_value !== 0) ? q.default_value : quantities.length - i;
    const instrument = q.quantity && !q.is_given ? compatibleInstruments(instruments, q.quantity).find((x) => x.scales?.length) : null;
    const m = { quantity_id: q.id, instrument_id: instrument?.id ?? null, scale_id: instrument?.scales[0].id ?? null, values: [], given_u: null };
    const groups = q.per_determination ? determinationsFor(definition, q.symbol)?.count ?? 0 : 0;
    if (q.is_given) {
      const value = q.slot_count ? q.default_value ?? 1 : base;
      const given_u = hasUncertainty(q) ? round(Math.abs(value) * 0.01) : null;
      if (groups) {
        const each = (o) => (q.slot_count ? value : round(value * (1 + 0.02 * o)));
        return { ...m, given_u, operator_replicas: Array.from({ length: groups }, (_, o) => [each(o)]) };
      }
      return { ...m, values: [value], given_u };
    }
    if (pointBased && q.per_point) {
      const at = (p) => base * (1 + p / (i + 2));
      if (q.repeated && q.replicas_per_point > 0) {
        return { ...m, point_replicas: Array.from({ length: points }, (_, p) => series(q.replicas_per_point, at(p))) };
      }
      return { ...m, values: Array.from({ length: points }, (_, p) => round(at(p))) };
    }
    if (groups) {
      const n = q.repeated ? replicas : 1;
      return { ...m, operator_replicas: Array.from({ length: groups }, (_, o) => series(n, base * (1 + 0.02 * o))) };
    }
    return { ...m, values: q.repeated ? series(replicas, base) : [base] };
  });
}

export function compareResults(autoDerived, studentResults, tolerances = {}, tolerancesU = {}) {
  const auto = autoDerived ?? [];
  const byStudent = new Map((studentResults ?? []).map((s) => [s.symbol, s]));
  return auto.map((d) => {
    const s = byStudent.get(d.symbol) ?? null;
    const sv = s ? s.value : null;
    const su = s && s.u_expanded != null ? s.u_expanded : null;
    const dValuePct = relPct(sv, d.value);
    const tol = tolerances[d.symbol] ?? null;
    const verdict =
      tol != null && dValuePct != null
        ? Math.abs(dValuePct) <= tol ? "pass" : "fail"
        : null;
    const dUPct = relPct(su, d.u_expanded);
    const tolU = tolerancesU[d.symbol] ?? null;
    const verdictU = hasUncertainty(d) && tolU != null && dUPct != null ? (Math.abs(dUPct) <= tolU ? "pass" : "fail") : null;
    return {
      symbol: d.symbol,
      name: d.name,
      unit: d.unit,
      hasUncertainty: hasUncertainty(d),
      auto: { value: d.value, u: d.u_expanded, ...("nu" in d ? { nu: d.nu } : {}) },
      student: s ? { value: sv, u: su } : null,
      dValue: sv == null ? null : sv - d.value,
      dValuePct,
      dU: su == null || d.u_expanded == null ? null : su - d.u_expanded,
      dUPct,
      verdict,
      verdictU,
    };
  });
}

export function draftMeasurementsByQuantity(measurements) {
  const map = new Map();
  for (const m of measurements ?? []) {
    map.set(m.quantity_id, {
      pointGroups: m.point_replicas ?? (m.values ?? []).map((v) => [v]),
      operatorGroups: m.operator_replicas ?? [],
      operatorInstruments: m.operator_instruments ?? [],
      values: m.values ?? [],
      value_u: m.given_u ?? null,
      instrument_id: m.instrument_id ?? null,
      scale_id: m.scale_id ?? null,
      appreciation: m.appreciation ?? null,
      appreciation_unit: m.appreciation_unit ?? null,
      ...(m.retired && { retired: m.retired }),
      ...(m.lost_appreciation && { lost_appreciation: m.lost_appreciation }),
      ...("default_value" in m && { default_value: m.default_value }),
      ...(m.before && { before: m.before }),
      ...(m.lost && { lost: m.lost }),
    });
  }
  return map;
}

export function prefillByQuantity(measurements) {
  const map = new Map();
  for (const m of measurements ?? []) {
    let e = map.get(m.quantity_id);
    if (!e) {
      e = {
        points: new Map(),
        operators: new Map(),
        operatorInstruments: [],
        instrument_id: m.instrument_id,
        scale_id: m.scale_id,
        value_u: m.value_u,
        appreciation: m.appreciation ?? null,
        appreciation_unit: m.appreciation_unit ?? null,
      };
      map.set(m.quantity_id, e);
    }
    const pidx = m.point_index ?? 0;
    if (!e.points.has(pidx)) e.points.set(pidx, []);
    e.points.get(pidx).push(m.value);
    const oidx = m.operator_index ?? 0;
    e.operatorInstruments[oidx] = {
      instrument_id: m.instrument_id,
      scale_id: m.scale_id,
      appreciation: m.appreciation ?? null,
      appreciation_unit: m.appreciation_unit ?? null,
    };
    if (!e.operators.has(oidx)) e.operators.set(oidx, []);
    e.operators.get(oidx).push(m.value);
    if (m.value_u != null) e.value_u = m.value_u;
    const shared = e.scale_id === m.scale_id && e.appreciation === (m.appreciation ?? null) && e.appreciation_unit === (m.appreciation_unit ?? null);
    if (!shared) e.mixed = true;
  }
  for (const e of map.values()) {
    const pIdx = [...e.points.keys()].sort((a, b) => a - b);
    e.pointGroups = pIdx.map((i) => e.points.get(i));
    e.operatorGroups = Array.from({ length: Math.max(-1, ...e.operators.keys()) + 1 }, (_, i) => e.operators.get(i) ?? []);
    e.values = e.pointGroups.flat();
    if (e.mixed) e.appreciation = e.appreciation_unit = null;
    delete e.mixed;
    delete e.points;
    delete e.operators;
  }
  return map;
}

export function submissionMeasurements(saved) {
  const choice = ({ instrument_id, scale_id, appreciation, appreciation_unit }) => ({
    instrument_id,
    scale_id,
    appreciation,
    appreciation_unit,
    retired: { instrument_id, scale_id },
  });
  return [...prefillByQuantity(saved)].map(([quantity_id, e]) => ({
    quantity_id,
    ...choice(e),
    values: e.values,
    given_u: e.value_u,
    point_replicas: e.pointGroups,
    operator_replicas: e.operatorGroups,
    operator_instruments: Array.from(e.operatorInstruments, (o) => o && choice(o)),
  }));
}

export function draftedKeys(measurements) {
  return new Set((measurements ?? []).flatMap((m) => {
    const own = (m.operator_replicas ?? []).flatMap((reps, i) => (reps.length ? `${m.quantity_id}#${i}` : []));
    return m.values?.length || own.length ? [m.quantity_id, ...own] : [];
  }));
}

export function analysisSections(analysis) {
  const parts = analysis?.parts ?? [];
  if (!parts.length) return [{ title: null, analysis }];
  const sharedSymbols = new Set([...(analysis.quantities ?? []), ...(analysis.derived ?? [])].map((x) => x.symbol));
  const isShared = (x) => sharedSymbols.has(x.symbol);
  return [
    { title: "Datos compartidos", analysis },
    ...parts.map((p) => {
      const part = p.analysis?.k == null && analysis.k != null ? { ...p.analysis, k: analysis.k, confidence: analysis.confidence } : p.analysis;
      if (![...(part?.quantities ?? []), ...(part?.derived ?? [])].some(isShared)) return { title: p.title, analysis: part };
      const own = (list) => (list ?? []).filter((x) => !isShared(x));
      return {
        title: p.title,
        analysis: { ...part, quantities: own(part.quantities), derived: own(part.derived) },
        measured: part.quantities ?? [],
        theoretical: part.derived ?? [],
      };
    }),
  ];
}

export function compareOptionGroups(definition, { result = null, section = null } = {}, current = "") {
  const options = definition?.compare_options;
  const shared = options?.shared ?? (definition?.quantities ?? []).map((q) => q.symbol);
  const ofPart = (id) => options?.parts?.[id] ?? shared;
  let groups;
  if (result) groups = [[null, options?.results?.[result] ?? shared]];
  else if (section) groups = [[null, section.part_id ? ofPart(section.part_id) : shared]];
  else {
    groups = [[null, shared]].concat(
      (definition?.parts ?? []).map((p) => [p.title, ofPart(p.id).filter((s) => !shared.includes(s))]),
    );
  }
  groups = groups.filter(([label, symbols]) => label == null || symbols.length);
  const offered = groups.some(([, symbols]) => symbols.includes(current));
  return result && current && !offered ? [["Guardada (fuera de alcance)", [current]], ...groups] : groups;
}

export function formulaScope(definition, kind, { id = "", symbol = "", section = null } = {}) {
  const scopes = definition?.formula_scopes;
  if (!scopes) return (definition?.quantities ?? []).map((q) => q.symbol);
  if (kind === "result") {
    if (symbol) return scopes.existing_results?.[symbol] ?? [];
    if (section) return scopes.part_results?.[section.part_id] ?? scopes.results;
    return [...new Set([scopes.results, ...Object.values(scopes.part_results ?? {})].flat())];
  }
  if (kind === "point_result") return scopes.point_results;
  if (kind === "axis") return scopes.axes;
  const byId = { intermediate: scopes.intermediates, aggregate: scopes.aggregates }[kind] ?? {};
  return byId[id ?? ""] ?? [];
}

export function formulaHelpHtml(symbols, functions = [], known = null) {
  const chip = (insert, label, title) =>
    `<button type="button" class="formula-chip" data-insert="${escapeHtml(insert)}" title="${escapeHtml(title)}">${label}</button>`;
  const all = [...new Set([...symbols, "pi", "e"])];
  const isKnown = (s) => !known || known.has(s) || s === "pi" || s === "e";
  const row = (chips) => (chips ? `<div class="formula-chips">${chips}</div>` : "");
  const symbolChips = all.filter(isKnown).map((s) => chip(s, symbolHtml(s), s)).join("");
  const derivedChips = all.filter((s) => !isKnown(s)).map((s) => chip(s, `<code>${escapeHtml(s)}</code>`, s)).join("");
  const functionChips = functions.map(([name, description]) => chip(`${name}()`, escapeHtml(name), description)).join("");
  return `<details class="formula-help"><summary>Símbolos y funciones</summary>${row(symbolChips)}${row(derivedChips)}${row(functionChips)}</details>`;
}

export function comparisonPairs(definition) {
  return new Map(Object.entries(definition?.resolved?.comparisons ?? {}));
}

export function compareMeasuredVsTheoretical(quantities, derived, pairs = new Map(), compatibility = {}, suffix = "") {
  const byQuantity = new Map((quantities ?? []).map((q) => [q.symbol, q]));
  return (derived ?? []).reduce((rows, d) => {
    const pair = pairs.get(d.symbol);
    const q = byQuantity.get(pair?.with);
    if (!q) return rows;
    const { factor = 1 } = pair;
    const mean = q.result?.mean;
    const u = q.result?.u_expanded;
    const ev = mean == null ? null : mean * factor;
    const eu = u == null ? null : u * Math.abs(factor);
    rows.push({
      symbol: q.symbol,
      theoreticalSymbol: d.symbol,
      name: q.name,
      unit: d.unit ?? q.unit,
      exp: { value: ev, u: eu },
      teo: { value: d.value, u: d.u_expanded },
      dValue: ev == null || !Number.isFinite(ev) ? null : ev - d.value,
      dValuePct: relPct(ev, d.value),
      dU: eu == null || d.u_expanded == null || !Number.isFinite(eu) ? null : eu - d.u_expanded,
      dUPct: relPct(eu, d.u_expanded),
      compatibility: [compatibility?.[d.symbol + suffix]].find((c) => c?.with === pair.with) ?? null,
    });
    return rows;
  }, []);
}

export function groupError(m, meta) {
  const name = meta.name ?? m.quantity_id;
  const empty = m.operator_replicas.length === 0 ? 0 : m.operator_replicas.findIndex((reps) => reps.length === 0);
  if (empty !== -1) {
    return `"${name}": falta cargar ${meta.groupLabel} ${empty + 1}.`;
  }
  if (meta.isGiven && meta.hasUncertainty !== false && m.given_u == null) {
    return `El dato "${name}" requiere la incertidumbre U.`;
  }
  return null;
}

export function validateMeasurements(measurements, analysisKind, metaMap = {}) {
  if (POINT_KINDS.includes(analysisKind)) {
    const pointCount = (m) => m.point_replicas?.length ?? m.values.length;
    const isSeries = (m) => metaMap[m.quantity_id]?.perPoint !== false && !metaMap[m.quantity_id]?.isGiven;
    const points = Math.max(0, ...measurements.filter(isSeries).map(pointCount));
    if (points < 2) {
      return analysisKind === "curva"
        ? "Cargá al menos 2 puntos completos para graficar la curva."
        : "Cargá al menos 2 puntos completos para el ajuste lineal.";
    }
    for (const m of measurements) {
      const meta = metaMap[m.quantity_id] ?? {};
      const name = meta.name ?? m.quantity_id;
      if (m.operator_replicas) {
        const error = meta.optional ? null : groupError(m, meta);
        if (error) return error;
      } else if (meta.isGiven) {
        if (m.values.length === 0 || (meta.hasUncertainty !== false && m.given_u == null)) {
          return meta.hasUncertainty === false
            ? `El dato "${name}" requiere un valor.`
            : `El dato "${name}" requiere valor e incertidumbre U.`;
        }
      } else if (meta.perPoint === false && !meta.optional && m.values.length === 0) {
        return `La magnitud compartida "${name}" no tiene valor cargado.`;
      }
    }
    return null;
  }
  for (const m of measurements) {
    const meta = metaMap[m.quantity_id] ?? {};
    const name = meta.name ?? m.quantity_id;
    if (meta.optional) {
      continue;
    }
    if (m.operator_replicas) {
      const error = groupError(m, meta);
      if (error) return error;
    } else if (meta.isGiven) {
      if (m.values.length === 0 || (meta.hasUncertainty !== false && m.given_u == null)) {
        return meta.hasUncertainty === false
          ? `El dato "${name}" requiere un valor.`
          : `El dato "${name}" requiere valor e incertidumbre U.`;
      }
    } else if (meta.isChrono) {
      if (m.values.length === 0) {
        return `"${name}": registrá al menos una lectura con el cronómetro antes de entregar.`;
      }
    } else if (m.values.length === 0) {
      return `La magnitud "${name}" no tiene lecturas cargadas.`;
    }
  }
  return null;
}

export function downloadJson(data, filename) {
  downloadBlob(new Blob([JSON.stringify(data, null, 2)], { type: "application/json" }), filename);
}

export function courseExportUrl(courseId, kind) {
  return `/api/academic/courses/${encodeURIComponent(courseId)}/export/${kind}.csv`;
}

export async function whileDisabled(button, task) {
  button.disabled = true;
  try {
    return await task();
  } finally {
    button.disabled = false;
  }
}

export function dispositionFilename(header, url = "") {
  const encoded = /filename\*=UTF-8''([^;]+)/i.exec(header ?? "")?.[1];
  if (encoded) {
    try {
      return decodeURIComponent(encoded.trim());
    } catch {}
  }
  return /filename="([^"]*)"/i.exec(header ?? "")?.[1] || url.split("?")[0].split("/").pop() || "descarga";
}

export function downloadBlob(blob, filename) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

export async function readJsonFile(file) {
  try {
    return JSON.parse(await file.text());
  } catch {
    throw new Error("El archivo no es un JSON válido.");
  }
}

export const FILE_ACCEPT = ".pdf,.png,.jpg,.jpeg,.gif,.doc,.docx,.odt,.xls,.xlsx,.ods,.csv,.txt";

export function fileSizeText(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  const round = (value) => Math.round(value * 10) / 10;
  const kb = round(bytes / 1024);
  const [value, unit] = kb < 1024 ? [kb, "KB"] : [round(bytes / (1024 * 1024)), "MB"];
  return `${value.toLocaleString("es-UY", { maximumFractionDigits: 1, useGrouping: false })} ${unit}`;
}

export function practiceFilesHtml(files, { canDelete = false } = {}) {
  if (!files.length) return "";
  const items = files.map((f) => `
    <li>
      <a href="/api/files/${encodeURIComponent(f.id)}" download="${escapeHtml(f.original_name)}" data-file-download="${escapeHtml(f.id)}">${escapeHtml(f.original_name)}</a>
      <span class="submission-meta">${fileSizeText(f.size)}</span>
      ${canDelete ? `<button type="button" class="link-button" data-file-delete="${escapeHtml(f.id)}">Borrar</button>` : ""}
    </li>`);
  return `<ul class="practice-files">${items.join("")}</ul>`;
}

export const MAX_SUBMISSION_FILES = 10;

export function submissionFilesHtml(files, { canAttach = false, uploading = false } = {}) {
  if (!canAttach && !files.length) return "";
  const full = files.length >= MAX_SUBMISSION_FILES;
  const count = canAttach ? ` <span class="submission-meta" data-pdf-skip>${files.length} de ${MAX_SUBMISSION_FILES}</span>` : "";
  const list = practiceFilesHtml(files, { canDelete: canAttach }) || `<p class="submission-meta">Todavía no hay adjuntos.</p>`;
  const form = !canAttach ? "" : full
    ? `<p class="submission-meta" data-pdf-skip>La entrega ya tiene ${MAX_SUBMISSION_FILES} adjuntos: borrá alguno para subir otro.</p>`
    : `<form class="practice-file-form submission-file-form" data-pdf-skip>
        <input type="file" name="file" accept="${FILE_ACCEPT}" required aria-label="Archivo adjunto" />
        <button type="submit"${uploading ? " disabled" : ""}>Subir</button>
      </form>`;
  return `<h4 class="measurement-section-title">Adjuntos${count}</h4>${list}${form}`;
}

export const TABLE_PAGE_SIZE = 25;

const fold = (value) => String(value ?? "").normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const isEmpty = (value) => value === null || value === undefined || value === "" || Number.isNaN(value);

function queryMatcher(query, fields) {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (!words.length) return null;
  return (member) => {
    const text = fold([fields(member)].flat().join(" "));
    return words.every((word) => text.includes(word));
  };
}

export function matchingMembers(members, ownFields, query, name) {
  const own = fold(ownFields.join(" "));
  const names = members.map((m) => fold(name(m)));
  const rest = fold(query).split(/\s+/).filter((word) => word && (!own.includes(word) || names.some((n) => n.includes(word))));
  return rest.length ? members.filter((_, i) => rest.some((word) => names[i].includes(word))) : [];
}

export function tableCount(items, { query = "", fields = () => [], members = (item) => [item] } = {}) {
  const all = items.reduce((n, item) => n + members(item).length, 0);
  const matches = queryMatcher(query, fields);
  const shown = matches ? items.filter((item) => members(item).some(matches)).reduce((n, item) => n + members(item).length, 0) : all;
  return { shown, all };
}

export function tableView(items, { query = "", fields = () => [], members = (item) => [item], sortKey = null, sortDir = "asc", page = 1, pageSize = TABLE_PAGE_SIZE } = {}) {
  const matches = queryMatcher(query, fields);
  let rows = matches ? items.filter((item) => members(item).some(matches)) : [...items];
  if (sortKey) {
    const sign = sortDir === "desc" ? -1 : 1;
    rows = rows
      .map((item) => [sortKey(item), item])
      .sort(([a], [b]) => {
        if (isEmpty(a) || isEmpty(b)) return isEmpty(a) - isEmpty(b);
        const diff = typeof a === "number" && typeof b === "number"
          ? a - b
          : String(a).localeCompare(String(b), "es", { sensitivity: "base", numeric: true });
        return sign * diff;
      })
      .map(([, item]) => item);
  }
  const total = rows.length;
  const pages = Math.max(1, Math.ceil(total / pageSize));
  const current = Math.min(Math.max(1, Math.trunc(page) || 1), pages);
  return { items: rows.slice((current - 1) * pageSize, current * pageSize), total, page: current, pages };
}

function tableBodyHtml(t, view, { columns, row }) {
  if (!view.total) return `<p class="submission-meta">Sin resultados para «${escapeHtml(t.query.trim())}».</p>`;
  const head = columns.map((c) => {
    if (!c.sort) return `<th>${escapeHtml(c.label)}</th>`;
    const active = c.label === t.sortKey;
    const dir = active ? (t.sortDir === "desc" ? "descending" : "ascending") : "none";
    const arrow = active ? (t.sortDir === "desc" ? "▼" : "▲") : "";
    return `<th aria-sort="${dir}"><button type="button" class="table-sort" data-table-sort="${escapeHtml(c.label)}">${escapeHtml(c.label)}<span aria-hidden="true">${arrow}</span></button></th>`;
  }).join("");
  return `<div class="data-table-wrap">
      <table class="data-table">
        <thead><tr>${head}</tr></thead>
        <tbody>${view.items.map(row).join("")}</tbody>
      </table>
    </div>`;
}

function pagerHtml(view, many) {
  if (view.pages < 2) return "";
  return `<nav class="table-pager" aria-label="Páginas de ${escapeHtml(many)}">
      <button type="button" data-table-page="-1"${view.page === 1 ? " disabled" : ""}>Anterior</button>
      <span class="submission-meta">Página ${view.page} de ${view.pages}</span>
      <button type="button" data-table-page="1"${view.page === view.pages ? " disabled" : ""}>Siguiente</button>
    </nav>`;
}

const detailFields = (row) => [...row.querySelectorAll("input[name], select[name], textarea[name]")];
const detailKey = (row) => detailFields(row).filter((f) => f.type === "hidden").map((f) => `${f.name}=${f.value}`).join("&");
const typedField = (field) => field.type !== "hidden" && field.type !== "file";

function keepDetailDrafts(container, redraw) {
  const drafts = new Map(
    [...container.querySelectorAll(".directory-detail-row")].map((row) => [
      detailKey(row),
      detailFields(row).filter(typedField).map((f) => [f.name, f.type === "checkbox" || f.type === "radio" ? f.checked : f.value]),
    ]),
  );
  redraw();
  container.querySelectorAll(".directory-detail-row").forEach((row) => {
    const fields = detailFields(row).filter(typedField);
    (drafts.get(detailKey(row)) ?? []).forEach(([name, value], i) => {
      const field = fields[i];
      if (field?.name !== name) return;
      if (typeof value === "boolean") field.checked = value;
      else field.value = value;
    });
  });
}

function tableToolbar(t, many) {
  const bar = document.createElement("div");
  bar.className = "table-toolbar";
  bar.innerHTML = `
    <input type="search" data-table-search placeholder="Buscar…" aria-label="Buscar ${escapeHtml(many)}" />
    <span class="submission-meta" aria-live="polite" data-table-count></span>
    <div data-table-pager></div>`;
  const input = bar.querySelector("[data-table-search]");
  input.value = t.query;
  const search = () => {
    t.query = input.value;
    t.page = 1;
    t.draw?.(true);
  };
  input.addEventListener("input", (event) => {
    if (!event.isComposing) search();
  });
  input.addEventListener("compositionend", search);
  input.addEventListener("focus", () => {
    t.focused = true;
  });
  input.addEventListener("blur", () => {
    queueMicrotask(() => {
      if (document.activeElement !== input) t.focused = false;
    });
  });
  return bar;
}

export function tableQuery(tables, key) {
  return tables[key]?.query ?? "";
}

export function resetTableSearch(tables, key, newId = null, queryBefore = "") {
  const t = tables[key];
  if (!t || t.query !== queryBefore || (!t.query && newId == null)) return;
  t.query = "";
  t.page = 1;
  t.showId = newId;
  const input = t.bar?.querySelector("[data-table-search]");
  if (input) input.value = "";
}

export function mountTable(box, tables, key, items, options) {
  const t = (tables[key] ??= { query: "", sortKey: null, sortDir: "asc", page: 1 });
  const { columns, fields, noun: [one, many], empty } = options;
  if (!items.length) {
    t.focused = false;
    t.showId = null;
    t.draw = null;
    box.innerHTML = `<p class="submission-meta">${escapeHtml(empty)}</p>`;
    return;
  }
  t.bar ??= tableToolbar(t, many);
  const body = document.createElement("div");
  body.className = "table-body";
  [...box.childNodes].forEach((node) => node !== t.bar && node.remove());
  if (t.bar.parentNode !== box) box.prepend(t.bar);
  box.append(body);
  const input = t.bar.querySelector("[data-table-search]");
  const nothingFocused = !document.activeElement || document.activeElement === document.body;
  if (t.focused && nothingFocused) input.focus();
  else if (document.activeElement !== input) t.focused = false;

  const paint = (...focusSelectors) => {
    const sortKey = columns.find((c) => c.sort && c.label === t.sortKey)?.sort;
    if (t.showId != null) {
      const idOf = options.id ?? ((item) => item.id);
      const all = tableView(items, { ...t, fields, members: options.members, sortKey, page: 1, pageSize: items.length }).items;
      const index = all.findIndex((item) => [idOf(item)].flat().includes(t.showId));
      if (index >= 0) t.page = Math.floor(index / TABLE_PAGE_SIZE) + 1;
      t.showId = null;
    }
    const view = tableView(items, { ...t, fields, members: options.members, sortKey });
    t.page = view.page;
    const { shown, all } = tableCount(items, { query: t.query, fields, members: options.members });
    t.bar.querySelector("[data-table-count]").textContent = shown === all
      ? `${all} ${all === 1 ? one : many}`
      : `${shown} de ${all} ${many}`;
    const pager = t.bar.querySelector("[data-table-pager]");
    pager.innerHTML = pagerHtml(view, many);
    body.innerHTML = tableBodyHtml(t, view, options);
    body.querySelectorAll("[data-table-sort]").forEach((button) => {
      button.addEventListener("click", () => {
        const label = button.dataset.tableSort;
        t.sortDir = t.sortKey === label && t.sortDir === "asc" ? "desc" : "asc";
        t.sortKey = label;
        t.page = 1;
        t.draw(true, `[data-table-sort="${cssEscape(label)}"]`);
      });
    });
    pager.querySelectorAll("[data-table-page]").forEach((button) => {
      button.addEventListener("click", () => {
        t.page += Number(button.dataset.tablePage);
        t.draw(true, `[data-table-page="${button.dataset.tablePage}"]:not(:disabled)`, "[data-table-page]:not(:disabled)");
      });
    });
    focusSelectors.map((selector) => box.querySelector(selector)).find(Boolean)?.focus();
    options.wire?.(body);
  };
  t.draw = (ownRedraw, ...focusSelectors) => {
    if (!ownRedraw) return paint(...focusSelectors);
    t.showId = null;
    keepDetailDrafts(body, () => paint(...focusSelectors));
  };
  t.draw(false);
}

export function foldOpen(folds, key, { open = false, force = false } = {}) {
  return force || (folds[key] ?? open);
}

export function foldHtml(folds, key, { summary, body, open = false, force = false, className = "", attrs = "" }) {
  const isOpen = foldOpen(folds, key, { open, force });
  return `<details class="fold${className ? ` ${className}` : ""}" data-fold="${escapeHtml(key)}"${attrs ? ` ${attrs}` : ""}${isOpen ? " open data-fold-drawn" : ""}${force ? " data-fold-forced" : ""}><summary>${summary}</summary>${body}</details>`;
}

const wiredFolds = new WeakSet();

export function foldToggleChoice(open, { drawn, forced }) {
  return forced || (drawn && open) ? null : open;
}

export function openFold(details) {
  if (details.open) return;
  details.setAttribute("data-fold-drawn", "");
  details.open = true;
}

export function wireFolds(root, folds) {
  if (wiredFolds.has(root)) return;
  wiredFolds.add(root);
  root.addEventListener("toggle", (event) => {
    const details = event.target;
    if (!details.matches?.("details[data-fold]")) return;
    const open = event.newState ? event.newState === "open" : details.open;
    const choice = foldToggleChoice(open, {
      drawn: details.hasAttribute("data-fold-drawn"),
      forced: details.hasAttribute("data-fold-forced"),
    });
    details.removeAttribute("data-fold-drawn");
    if (choice !== null) folds[details.dataset.fold] = choice;
  }, true);
}

export function revealFold(el, folds) {
  for (let d = el?.closest("details[data-fold]"); d; d = d.parentElement?.closest("details[data-fold]")) {
    d.open = true;
    if (!d.hasAttribute("data-fold-forced")) folds[d.dataset.fold] = true;
  }
}

export function unseenProblems(seenByPractice, practiceId, problems) {
  const seen = seenByPractice.get(practiceId) ?? new Set();
  seenByPractice.set(practiceId, new Set(problems.map((p) => p.message)));
  return problems.filter((p) => !seen.has(p.message));
}

export function problemFoldsToOpen(folds, problems, fresh, keyOf) {
  const keys = problems.filter((p) => fresh.includes(p) || folds[keyOf(p)] === undefined).map(keyOf);
  return [...new Set(keys)];
}

export function layoutProblemFold(message, hasParts) {
  if (!hasParts) return "config";
  return message.startsWith('la parte "') ? "part" : "quantity";
}
