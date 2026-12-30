import { edited, escapeHtml, foldHtml } from "./lib.js";

const KINDS = [
  { kind: "informe", category: "Informes", label: "Informes", fresh: "Los informes nuevos van" },
  { kind: "pregunta", category: "Preguntas", label: "Preguntas", fresh: "Las preguntas nuevas van" },
  { kind: "parcial", category: "Parciales", label: "Parciales", fresh: "Los parciales nuevos van" },
  { kind: "examen", category: "Examen", label: "Examen", fresh: "El examen nuevo va" },
  { kind: "concepto", category: "Concepto", label: "Concepto", fresh: "El concepto nuevo va" },
];
const COLUMNS = {
  informe: { kind: "informe", label: "puntos del informe" },
  count: { kind: "pregunta", label: "cantidad de preguntas" },
  points: { kind: "pregunta", label: "puntos de cada pregunta" },
};
const MAX_POINTS = 100000;
const MAX_ITEMS = 500;
const MAX_COUNT = 50;
const TOLERANCE = 1e-9;
const REMOVE = "Para quitar ítems usá el esquema de abajo.";
const MIXED = "Puntajes distintos: se editan abajo";

const tidy = (value) => Number(value.toFixed(9));
const exact = (value) => tidy(value).toLocaleString("es-UY", { maximumFractionDigits: 9, useGrouping: false });
const same = (a, b) => Math.abs(a - b) <= TOLERANCE;
const sum = (items) => items.reduce((acc, item) => acc + item.weight_points, 0);
const isMixed = (items) => items.some((item) => !same(item.weight_points, items[0].weight_points));
const pointsText = (items) => (items.length ? String(tidy(items[0].weight_points)) : "");
const sharedScale = (items) =>
  (items.some((item) => !same(item.weight_points, item.max_points)) && items.every((item) => same(item.max_points, items[0].max_points)) ? String(items[0].max_points) : "");
const generalName = (column) => `general.${column}`;
const cellName = (practice, column) => `practice.${practice.id}.${column}`;
const overName = (kind) => `over.${kind}`;

function schemeGroups(book, practices) {
  const rows = new Set(practices.map((practice) => practice.id));
  const groups = new Map();
  const others = [];
  for (const category of book.categories) {
    for (const item of category.items) {
      const byPractice = category.kind === "informe" || category.kind === "pregunta";
      if (category.kind === "otro" || (byPractice && !rows.has(item.practice_id))) {
        others.push(item);
        continue;
      }
      const key = byPractice ? `${category.kind}.${item.practice_id}` : category.kind;
      groups.set(key, [...(groups.get(key) ?? []), { ...item, category }]);
    }
  }
  return { others, of: (kind, practice) => groups.get(practice ? `${kind}.${practice.id}` : kind) ?? [] };
}

function mostCommon(values) {
  const counts = new Map();
  values.forEach((value) => counts.set(value, (counts.get(value) ?? 0) + 1));
  return [...counts].reduce((best, entry) => (entry[1] > best[1] ? entry : best), ["", 0])[0];
}

export function gradeTableState(book, practices, drawn = null) {
  const groups = schemeGroups(book, practices);
  const values = {};
  for (const [column, { kind }] of Object.entries(COLUMNS)) {
    const read = column === "count" ? (items) => String(items.length) : pointsText;
    const existing = practices.map((practice) => groups.of(kind, practice)).filter((items) => items.length);
    const general = drawn?.values[generalName(column)] ?? mostCommon(existing.filter((items) => !isMixed(items)).map(read));
    values[generalName(column)] = general;
    for (const practice of practices) {
      const name = cellName(practice, column);
      const items = groups.of(kind, practice);
      if (items.length) values[name] = read(items) === general ? "" : read(items);
      else if (column === "points") values[name] = "";
      else if (drawn?.groups.of(kind, practice).length) values[name] = "0";
      else values[name] = drawn?.values[name] ?? (existing.length ? "0" : "");
    }
  }
  const parciales = groups.of("parcial");
  values["parcial.count"] = parciales.length ? String(parciales.length) : "";
  for (const kind of ["parcial", "examen", "concepto"]) values[`${kind}.points`] = pointsText(groups.of(kind));
  for (const { kind } of KINDS) {
    const shown = kind === "informe" || kind === "pregunta" ? practices.flatMap((practice) => groups.of(kind, practice)) : groups.of(kind);
    values[overName(kind)] = sharedScale(shown);
  }
  const mixed = new Set([
    ...practices.flatMap((practice) => ["informe", "pregunta"].filter((kind) => isMixed(groups.of(kind, practice))).map((kind) => `${kind}.${practice.id}`)),
    ...["parcial", "examen", "concepto"].filter((kind) => isMixed(groups.of(kind))),
  ]);
  return { values, mixed, groups, others: { count: groups.others.length, points: tidy(sum(groups.others)) } };
}

function tableFields(practices, groups) {
  const columns = Object.entries(COLUMNS);
  const single = (kind, label) => {
    const count = groups.of(kind).length;
    return { name: `${kind}.points`, type: "points", label: count > 1 ? `${label} (${count} ítems): puntos de cada uno` : `${label}: puntos` };
  };
  const type = (column) => (column === "count" ? "count" : "points");
  return [
    ...columns.map(([column, { label }]) => ({ name: generalName(column), type: type(column), label: `General: ${label}` })),
    ...practices.flatMap((practice) =>
      columns.map(([column, { label }]) => ({ name: cellName(practice, column), type: type(column), label: `${practice.name}: ${label}` }))),
    { name: "parcial.count", type: "count", label: "Parciales: cantidad" },
    { name: "parcial.points", type: "points", label: "Parciales: puntos de cada uno" },
    single("examen", "Examen"),
    single("concepto", "Concepto"),
    ...KINDS.map(({ kind, label }) => ({ name: overName(kind), type: "over", label: `${label}: se corrige sobre` })),
  ];
}

const inRange = (value) => value + TOLERANCE >= 0.01 && value <= MAX_POINTS;
const COUNT_RULE = `tiene que ser un número entero entre 0 y ${MAX_COUNT}.`;
const RULES = {
  count: [(value) => Number.isInteger(value) && value >= 0, COUNT_RULE],
  points: [(value) => value === 0 || inRange(value), "tiene que ser 0 o un número entre 0,01 y 100.000."],
  over: [inRange, "tiene que ser un número entre 0,01 y 100.000, o quedar vacío."],
};

export function gradeTablePlan(book, practices, values) {
  const groups = schemeGroups(book, practices);
  const problems = new Set();
  const numbers = {};
  const labels = {};
  for (const { name, type, label } of tableFields(practices, groups)) {
    labels[name] = label;
    const text = String(values[name] ?? "").trim();
    const [valid, message] = RULES[type];
    numbers[name] = Number(text);
    if (text !== "" && !valid(numbers[name])) {
      problems.add(`${label}: ${message}`);
      numbers[name] = null;
    }
  }
  const blank = (name) => String(values[name] ?? "").trim() === "";
  const source = (practice, column) => {
    const name = cellName(practice, column);
    return blank(name) ? generalName(column) : name;
  };

  const add = [];
  const weights = [];
  const touched = new Set();
  const destinations = new Set();
  let creates = 0;
  const subtotals = Object.fromEntries(KINDS.map(({ kind }) => [kind, 0]));
  const used = new Set(book.categories.flatMap((category) => category.items.map((item) => `${category.kind}:${item.name.trim().toLowerCase()}`)));
  const freeNames = (kind, itemName) => {
    let number = 0;
    return () => {
      for (;;) {
        const name = itemName((number += 1));
        const key = `${kind}:${name.trim().toLowerCase()}`;
        if (used.has(key)) continue;
        used.add(key);
        return name;
      }
    };
  };
  const settle = (kind, items, countName, pointsName, itemName, practiceId = null) => {
    const points = numbers[pointsName];
    const count = countName ? numbers[countName] : points === 0 ? 0 : Math.max(items.length, 1);
    const tooMany = count > Math.max(MAX_COUNT, items.length) && !isMixed(items);
    if (tooMany) problems.add(`${labels[countName]}: ${COUNT_RULE}`);
    const invalid = count === null || points === null || tooMany;
    const removes = items.length > 0 && !invalid && (count < items.length || points === 0);
    if (isMixed(items) || invalid || removes) {
      if (!isMixed(items) && removes) problems.add(`${labels[count < items.length && countName ? countName : pointsName]}: ya hay ítems creados. ${REMOVE}`);
      subtotals[kind] += sum(items);
      return;
    }
    if (count === 0) {
      if (points > 0 && countName && blank(countName)) {
        const missing = practiceId && !numbers[generalName("points")] ? `practice.${practiceId}.count` : countName;
        problems.add(`${labels[missing]}: falta indicar cuántos ítems son.`);
      } else if (points > 0 && practiceId && pointsName === `practice.${practiceId}.points`) {
        problems.add(`${labels[`practice.${practiceId}.count`]}: está en 0, pero la práctica tiene puntos propios. Poné la cantidad o vaciá los puntos.`);
      }
      return;
    }
    if (points === 0) {
      const ownCount = practiceId && countName === `practice.${practiceId}.count` && pointsName === generalName("points");
      if (practiceId && !blank(pointsName) && !ownCount) return;
      problems.add(`${labels[ownCount && !blank(pointsName) ? `practice.${practiceId}.points` : pointsName]}: falta indicar cuánto vale.`);
      return;
    }
    for (const item of items) {
      const kept = same(item.weight_points, points);
      subtotals[kind] += kept ? item.weight_points : points;
      if (kept) continue;
      weights.push({ id: item.id, weight_points: points });
      touched.add(item.category.id);
    }
    if (count === items.length) return;
    creates += count - items.length;
    subtotals[kind] += (count - items.length) * points;
    const sameKind = book.categories.filter((category) => category.kind === kind);
    const target = sameKind.find((category) => practiceId && category.items.some((item) => item.practice_id === practiceId)) ?? sameKind[0];
    if (target) destinations.add(target);
    const nextName = freeNames(kind, itemName);
    for (let index = items.length; index < count && add.length + weights.length <= MAX_ITEMS; index += 1) {
      add.push({
        kind,
        category_name: KINDS.find((entry) => entry.kind === kind).category,
        name: nextName(),
        max_points: numbers[overName(kind)] || points,
        weight_points: points,
        practice_id: practiceId,
      });
    }
  };
  practices.forEach((practice) =>
    settle("informe", groups.of("informe", practice), null, source(practice, "informe"), (n) => `Informe ${n === 1 ? "" : `${n} `}– ${practice.name}`, practice.id));
  practices.forEach((practice) =>
    settle("pregunta", groups.of("pregunta", practice), source(practice, "count"), source(practice, "points"), (n) => `Pregunta ${n} – ${practice.name}`, practice.id));
  settle("parcial", groups.of("parcial"), "parcial.count", "parcial.points", (n) => `Parcial ${n}`);
  settle("examen", groups.of("examen"), null, "examen.points", () => "Examen");
  settle("concepto", groups.of("concepto"), null, "concepto.points", () => "Concepto");
  if (add.length + weights.length > MAX_ITEMS) problems.add(`Se pueden guardar hasta ${MAX_ITEMS} cambios por vez.`);

  const targets = [];
  for (const { kind, category: name } of KINDS) {
    const receiving = book.categories.filter((category) => category.kind === kind && destinations.has(category));
    receiving.forEach((category) => touched.add(category.id));
    if (receiving.length > 1 || receiving.some((category) => category.name !== name)) targets.push({ kind, names: receiving.map((category) => category.name) });
  }
  const total = tidy(Object.values(subtotals).reduce((acc, value) => acc + value, 0) + sum(groups.others));
  for (const kind of Object.keys(subtotals)) subtotals[kind] = tidy(subtotals[kind]);
  return {
    add,
    creates,
    weights,
    subtotals,
    total,
    targets,
    converts: book.categories
      .filter((category) => category.equal_items && touched.has(category.id))
      .map(({ id, name, items, total_points }) => ({ id, name, lost_total: items.length ? null : total_points })),
    problems: [...problems],
  };
}

export function gradeTableRequest(book, { add, weights }) {
  return {
    expected: book.categories.flatMap((category) =>
      category.items.map((item) => ({ id: item.id, weight_points: item.weight_points, practice_id: item.practice_id ?? null, kind: category.kind }))),
    add,
    weights,
  };
}

function planSummary({ creates, weights }) {
  if (creates + weights.length === 0) return "No hay cambios para guardar.";
  const created = creates === 1 ? "Se crea 1 ítem" : `Se crean ${creates} ítems`;
  const changed = weights.length === 1 ? "cambia 1 puntaje" : `cambian ${weights.length} puntajes`;
  if (creates === 0) return `C${changed.slice(1)}.`;
  return weights.length === 0 ? `${created}.` : `${created} y ${changed}.`;
}

export function gradePreviewHtml(plan, others) {
  const notes = [
    ...plan.targets.map(({ kind, names }) =>
      `${KINDS.find((entry) => entry.kind === kind).fresh} ${names.length > 1 ? "a las categorías" : "a la categoría"} ${new Intl.ListFormat("es").format(names.map((name) => `«${name}»`))}${names.length > 1 ? ", según la práctica" : ""}.`),
    ...plan.converts.map(({ name, lost_total }) =>
      `${name} deja de repartirse en partes iguales${lost_total == null ? "" : ` y pierde su total de ${exact(lost_total)} puntos: pasa a valer la suma de sus ítems`}.`),
  ];
  return `
    ${plan.problems.length ? `<ul class="warnings" data-grade-table-problems>${plan.problems.map((text) => `<li>${escapeHtml(text)}</li>`).join("")}</ul>` : ""}
    <p>${KINDS.map(({ kind, label }) => `${label}: <strong>${exact(plan.subtotals[kind])}</strong>`).join(" · ")}</p>
    ${others.count ? `<p>Otros ítems: ${exact(others.points)} puntos</p>` : ""}
    <p>Total del curso: <strong data-grade-table-total>${exact(plan.total)}</strong> puntos</p>
    ${notes.map((text) => `<p>${escapeHtml(text)}</p>`).join("")}
    <p data-grade-table-summary>${planSummary(plan)}</p>
  `;
}

function fieldHtml(state, { name, type, label }, { cell = false, labelled = false } = {}) {
  return `<input type="number" name="${escapeHtml(name)}" min="0" step="${type === "count" ? 1 : "any"}" value="${escapeHtml(state.values[name])}" placeholder="${type === "over" ? "Igual" : "0"}"${cell ? " data-grade-table-cell" : ""}${labelled ? "" : ` aria-label="${escapeHtml(label)}"`} />`;
}

function practicesTableHtml(state, practices, fields) {
  if (!practices.length) return `<p class="submission-meta">Este curso todavía no tiene prácticas publicadas.</p>`;
  const td = (name, cell) => `<td>${fieldHtml(state, fields.get(name), { cell })}</td>`;
  const row = (practice) => {
    const mixed = (kind) => state.mixed.has(`${kind}.${practice.id}`);
    const questions = state.groups.of("pregunta", practice);
    return `
      <tr data-grade-table-practice="${escapeHtml(practice.id)}">
        <th scope="row">${escapeHtml(practice.name)}</th>
        ${mixed("informe") ? `<td>${MIXED}</td>` : td(cellName(practice, "informe"), true)}
        ${mixed("pregunta")
          ? `<td colspan="2">${questions.length} preguntas, ${exact(sum(questions))} puntos. ${MIXED}</td>`
          : `${td(cellName(practice, "count"), true)}${td(cellName(practice, "points"), true)}`}
      </tr>
    `;
  };
  return `
    <p class="submission-meta">Una celda vacía usa el valor general. Las que tienen un valor propio se ven en negrita y con borde grueso. Con 0, la práctica no lleva ese ítem.</p>
    <div class="data-table-wrap">
      <table class="data-table grade-table">
        <thead>
          <tr><th scope="col" rowspan="2">Práctica</th><th scope="col">Informe</th><th scope="colgroup" colspan="2">Preguntas</th></tr>
          <tr><th scope="col">Puntos</th><th scope="col">Cantidad</th><th scope="col">Puntos de cada una</th></tr>
        </thead>
        <tbody>
          <tr>
            <th scope="row">General (todas las prácticas)</th>
            ${Object.keys(COLUMNS).map((column) => td(generalName(column), false)).join("")}
          </tr>
          ${practices.map(row).join("")}
        </tbody>
        <tfoot>
          <tr>
            <th scope="row">Se corrige sobre</th>
            ${td(overName("informe"), false)}
            <td colspan="2">${fieldHtml(state, fields.get(overName("pregunta")))}</td>
          </tr>
        </tfoot>
      </table>
    </div>
  `;
}

export function gradeTableHtml(book, state, practices, { folds = {}, open = false, saving = false } = {}) {
  const fields = new Map(tableFields(practices, state.groups).map((field) => [field.name, field]));
  const extra = (kind, names) => (state.mixed.has(kind)
    ? `<p class="submission-meta">${KINDS.find((entry) => entry.kind === kind).label}: ${exact(sum(state.groups.of(kind)))} puntos. ${MIXED}</p>`
    : [...names, overName(kind)]
        .map((name) => `<label>${escapeHtml(fields.get(name).label)} ${fieldHtml(state, fields.get(name), { labelled: true })}</label>`)
        .join(""));
  return foldHtml(folds, `grade-table:${book.course.id}`, {
    summary: "Armar por práctica",
    open,
    className: "grade-table-fold",
    body: `
      <form id="grade-table-form" data-course-id="${escapeHtml(book.course.id)}" novalidate>
        <fieldset ${saving ? "disabled" : ""}>
          ${practicesTableHtml(state, practices, fields)}
          <div class="grade-schema-row">${extra("parcial", ["parcial.count", "parcial.points"])}</div>
          <div class="grade-schema-row">${extra("examen", ["examen.points"])}${extra("concepto", ["concepto.points"])}</div>
          <p class="submission-meta">«Se corrige sobre» es la escala con la que se cargan las notas de los ítems nuevos; vacío, es igual a sus puntos. Los ítems que ya existen conservan la suya.</p>
          <div class="grade-table-preview" aria-live="polite"></div>
          <div class="detail-actions"><button type="submit">Guardar esquema</button></div>
        </fieldset>
      </form>
    `,
  });
}

export function isSubmittedTable(form, submitted) {
  return form.id === "grade-table-form" && submitted?.id === form.id && submitted.dataset.courseId === form.dataset.courseId;
}

const drawnTables = new WeakMap();
const saving = new Set();
const outdated = new WeakSet();

export function lockGradeTable(root, books) {
  books.forEach((book) => outdated.add(book));
  const form = root.querySelector("#grade-table-form");
  if (!form) return;
  form.dataset.outdated = "1";
  form.querySelector("fieldset").disabled = true;
}

function readValues(form, state) {
  const values = { ...state.values };
  for (const field of form.elements) {
    if (field.name in values) values[field.name] = field.validity.badInput ? "no es un número" : field.value;
  }
  return values;
}

export function drawGradeTable(root, book, practices, { folds, submitted }) {
  const old = root.querySelector("#grade-table-form");
  const redrawn = old?.dataset.courseId === book.course.id;
  const typed = redrawn && !isSubmittedTable(old, submitted) && [...old.elements].some((field) => field.name && !field.validity.badInput && edited(field));
  const state = gradeTableState(book, practices, typed ? drawnTables.get(old) : null);
  return {
    state,
    html: gradeTableHtml(book, state, practices, { folds, open: redrawn ? old.closest("details").open : book.categories.length === 0, saving: saving.has(book.course.id) || outdated.has(book) }),
  };
}

export function wireGradeTable(root, book, practices, state, save) {
  const form = root.querySelector("#grade-table-form");
  const preview = form.querySelector(".grade-table-preview");
  const button = form.querySelector('button[type="submit"]');
  drawnTables.set(form, state);
  if (outdated.has(book)) form.dataset.outdated = "1";
  let shown = "";
  const refresh = () => {
    const values = readValues(form, state);
    for (const field of form.querySelectorAll("[data-grade-table-cell]")) {
      const general = Number(values[generalName(field.name.split(".").at(-1))]);
      field.placeholder = Number.isFinite(general) ? exact(general) : "0";
    }
    const plan = gradeTablePlan(book, practices, values);
    const html = gradePreviewHtml(plan, state.others);
    if (html !== shown) preview.innerHTML = shown = html;
    button.disabled = plan.problems.length > 0 || plan.add.length + plan.weights.length === 0;
    return plan;
  };
  refresh();
  form.addEventListener("input", refresh);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const courseId = book.course.id;
    const plan = refresh();
    if (button.matches(":disabled")) return;
    const fieldset = form.querySelector("fieldset");
    saving.add(courseId);
    fieldset.disabled = true;
    try {
      await save(gradeTableRequest(book, plan), form);
    } finally {
      saving.delete(courseId);
      const current = root.querySelector("#grade-table-form");
      if (current?.dataset.courseId === courseId) {
        current.querySelector("fieldset").disabled = "outdated" in current.dataset;
        const submit = current.querySelector('button[type="submit"]');
        if (document.activeElement === document.body) (submit.matches(":disabled") ? current.closest("details").querySelector("summary") : submit).focus();
      }
    }
  });
}
