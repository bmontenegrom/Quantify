import { sideData, state } from "./state.js";
import {
  gradebookCourseFilter, teacherGradebook, gradeStatus, gradeSchema, studentGrades,
} from "./dom.js";
import { fetchList, postJson, putJson, deleteJson, downloadFile } from "./api.js";
import { escapeHtml, format, teacherView, edited, keepTyped, studentTotals, courseExportUrl, whileDisabled, wireFolds } from "./lib.js";
import { RELOAD_FAILED, showError, showToast } from "./toast.js";
import { studentAttendanceHtml, correctionMark, reapplyCorrections, attendanceSavesSettled } from "./attendance.js";
import { drawGradeTable, lockGradeTable, wireGradeTable } from "./grade-table.js";
import { downloadGradebookPdf } from "./pdf-gradebook.js";
import { domToPdf, downloadPdf, insertAfterTitle, pdfDocument, pdfFileName, pdfText } from "./pdf.js";

const KINDS = ["pregunta", "informe", "parcial", "examen", "concepto", "otro"];

const gradeRounds = { teach: { requested: 0, applied: 0 }, take: { requested: 0, applied: 0 } };

export async function loadGrades(side = state.side) {
  const round = gradeRounds[side];
  const request = ++round.requested;
  const since = correctionMark();
  const books = await fetchList("/api/grades", side);
  if (request < round.applied) return books;
  round.applied = request;
  reapplyCorrections(books, since);
  sideData(side).gradebooks = books;
  if (side === state.side && teacherView(state)) renderGradeCourseOptions();
  return books;
}

export function renderGradeCourseOptions() {
  const selected = state.highlightedCourseId || gradebookCourseFilter.value;
  gradebookCourseFilter.innerHTML = state.academic.courses
    .map((course) => `<option value="${escapeHtml(course.id)}">${escapeHtml(course.name)} (${escapeHtml(course.term)})${course.active === false ? " (archivado)" : ""}</option>`)
    .join("");
  if (state.academic.courses.some((course) => course.id === selected)) gradebookCourseFilter.value = selected;
}

export function gradeItems(book) {
  return book.categories.flatMap((category) => category.items);
}

export function gradePct(value) {
  return `${format(Math.floor(value * 100 + 1e-9) / 100)} %`;
}

export function totalText(points, possible, percent) {
  return `${format(points)} / ${format(possible)}${percent == null ? "" : ` (${gradePct(percent)})`}`;
}

export const PUBLISHED_NOTICE = "Resultado publicado: los alumnos ven los cambios.";

export function templateScale(kind) {
  if (kind === "0-12") {
    return [95, 90, 85, 80, 75, 70, 65, 60, 55, 50, 35, 20, 0].map((min_pct, index) => ({
      label: String(12 - index),
      min_pct,
      passing: 12 - index >= 3,
    }));
  }
  return [
    ["Excelente", 90, true],
    ["Muy bueno", 75, true],
    ["Bueno", 60, true],
    ["Aceptable", 50, true],
    ["Insuficiente", 30, false],
    ["Muy insuficiente", 0, false],
  ].map(([label, min_pct, passing]) => ({ label, min_pct, passing }));
}

export function scaleText(summary) {
  return summary.scale_label ? `${summary.scale_label} (${summary.passing ? "aprobatoria" : "no aprobatoria"})` : "-";
}

export function outcomeText(summary) {
  return summary.outcome ?? "-";
}

export function missingText(summary) {
  const missing = summary.missing_minimums ?? [];
  return missing.length
    ? `Falta mínimo en ${missing.map((entry) => `${entry.name} (${gradePct(entry.pct)} de ${format(entry.min_pct)} %)`).join(", ")}`
    : "";
}

export function judgmentHtml(summary, withOutcome = true) {
  const missing = missingText(summary);
  return `Nota: <strong>${escapeHtml(scaleText(summary))}</strong>${withOutcome ? ` · Estado: <strong>${escapeHtml(outcomeText(summary))}</strong>` : ""}${missing ? ` · <span class="grade-missing">${escapeHtml(missing)}</span>` : ""}`;
}

const missingSmall = (summary) => {
  const missing = missingText(summary);
  return missing ? `<small class="grade-missing">${escapeHtml(missing)}</small>` : "";
};

const scaleCell = (summary, withMissing) => `${escapeHtml(scaleText(summary))}${withMissing ? missingSmall(summary) : ""}`;

const outcomeCell = (summary) => `${escapeHtml(outcomeText(summary))}${missingSmall(summary)}`;

export const publishedNotice = (book) => (book.course.results_published ? `<p class="warnings" data-published-notice>${PUBLISHED_NOTICE}</p>` : "");

export function listPayload(kind, rows) {
  return rows.map((row) => ({
    label: row.label.trim(),
    min_pct: Number(row.min_pct),
    ...(kind === "scale" && { passing: Boolean(row.passing) }),
  }));
}

export function templateReplacesRows(rows, template) {
  return rows.length > 0 && JSON.stringify(listPayload("scale", rows)) !== JSON.stringify(template);
}

export function readListRows(form) {
  return [...form.querySelectorAll("tr[data-row]")].map((row) => ({
    label: row.querySelector('[name="label"]').value,
    min_pct: row.querySelector('[name="min_pct"]').value,
    passing: row.querySelector('[name="passing"]')?.checked ?? false,
  }));
}

function listRow(kind, row = {}) {
  return `
    <tr data-row>
      <td><input name="label" required maxlength="60" value="${escapeHtml(row.label ?? "")}" aria-label="${kind === "scale" ? "Nota" : "Estado"}" /></td>
      <td><input name="min_pct" type="number" required min="0" max="100" step="any" value="${row.min_pct ?? ""}" aria-label="Desde %" /></td>
      ${kind === "scale" ? `<td><input name="passing" type="checkbox" ${row.passing ? "checked" : ""} aria-label="Aprueba" /></td>` : ""}
      <td class="detail-actions">
        ${kind === "scale" ? "" : `<button type="button" data-row-up title="Subir">↑</button>
        <button type="button" data-row-down title="Bajar">↓</button>`}
        <button type="button" class="btn-danger" data-row-remove>Quitar</button>
      </td>
    </tr>
  `;
}

export function courseListDrafts(forms, courseId, submitted) {
  return new Map(
    [...forms]
      .filter((form) => form !== submitted && form.dataset.courseId === courseId)
      .map((form) => [form.dataset.listForm, readListRows(form)]),
  );
}

function listEditor(kind, rows, courseId) {
  const scale = kind === "scale";
  return `
    <h4>${scale ? "Escala" : "Estados del curso"}</h4>
    <p class="submission-meta">${scale
      ? "La nota es el corte con mayor «Desde %» que alcanza el % total del alumno."
      : "Al alumno le toca el primer estado que alcanza su % total con todos los mínimos cumplidos; si ninguno, el último. Sin estados, no se muestra estado."}</p>
    <form class="grade-list-form" data-list-form="${kind}" data-course-id="${escapeHtml(courseId)}">
      ${scale ? `<div class="detail-actions"><button type="button" data-template="udelar">Plantilla UdelaR</button><button type="button" data-template="0-12">Plantilla 0–12</button></div>` : ""}
      <div class="data-table-wrap">
        <table class="data-table">
          <thead><tr><th>${scale ? "Nota" : "Estado"}</th><th>Desde %</th>${scale ? "<th>Aprueba</th>" : ""}<th></th></tr></thead>
          <tbody>${rows.map((row) => listRow(kind, row)).join("")}</tbody>
        </table>
      </div>
      <div class="detail-actions">
        <button type="button" data-row-add>Agregar fila</button>
        <button type="submit">${scale ? "Guardar escala" : "Guardar estados"}</button>
      </div>
    </form>
  `;
}

function wireListForm(book, form) {
  const kind = form.dataset.listForm;
  const tbody = form.querySelector("tbody");
  const fill = (rows) => {
    tbody.innerHTML = rows.map((row) => listRow(kind, row)).join("");
  };
  form.addEventListener("input", () => {
    form.dataset.dirty = "1";
  });
  form.addEventListener("click", (event) => {
    const button = event.target.closest("button[type=button]");
    if (!button) return;
    const row = button.closest("tr");
    if (button.dataset.template) {
      const template = templateScale(button.dataset.template);
      if (templateReplacesRows(readListRows(form), template) && !window.confirm("Se reemplazan las filas de la escala por la plantilla. ¿Seguir?")) return;
      fill(template);
    } else if (button.hasAttribute("data-row-add")) tbody.insertAdjacentHTML("beforeend", listRow(kind));
    else if (button.hasAttribute("data-row-remove")) row.remove();
    else if (button.hasAttribute("data-row-up")) row.previousElementSibling?.before(row);
    else if (button.hasAttribute("data-row-down")) row.nextElementSibling?.after(row);
    form.dataset.dirty = "1";
    savedElsewhere.delete(schemaFormKey(form));
  });
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const what = kind === "scale" ? "la escala" : "los estados";
    if (book.course.results_published && !window.confirm(`${PUBLISHED_NOTICE} ¿Guardar ${what}?`)) return;
    const url = `/api/grades/courses/${encodeURIComponent(book.course.id)}/${kind === "scale" ? "scale" : "outcomes"}`;
    schemaAction(() => putJson(url, { items: listPayload(kind, readListRows(form)) }), kind === "scale" ? "Escala guardada" : "Estados guardados", form);
  });
}

export function renderKindTotals(summary) {
  return `
    <div class="metrics">
      ${summary.totals_by_category
        .map(
          (total) => `
            <div class="metric">
              <div class="metric-label">${escapeHtml(total.name)}</div>
              <div class="metric-value">${totalText(total.points, total.possible, total.pct)}</div>
            </div>
          `,
        )
        .join("")}
    </div>
  `;
}

export function renderStudentGradeTable(summary) {
  return `
    <div class="data-table-wrap">
      <table class="data-table">
        <thead>
          <tr>
            <th>Categoría</th>
            <th>Item</th>
            <th>Puntaje</th>
            <th>Aporte</th>
            <th>Comentario</th>
          </tr>
        </thead>
        <tbody>
          ${summary.scores
            .map(
              (score) => `
                <tr>
                  <td>${escapeHtml(summary.totals_by_category.find((total) => total.category_id === score.category_id)?.name ?? "")}</td>
                  <td>${escapeHtml(score.name)}</td>
                  <td>${score.raw_points == null ? "-" : format(score.raw_points)} / ${format(score.max_points)}${score.source === "informe" ? ` <small class="grade-source" title="Nota copiada de la revisión aprobada del informe">del informe</small>` : ""}</td>
                  <td>${format(score.normalized_points)} / ${format(score.weight_points)}</td>
                  <td>${escapeHtml(score.comment ?? "")}</td>
                </tr>
              `,
            )
            .join("")}
        </tbody>
      </table>
    </div>
  `;
}

function scoreCount(book, itemIds) {
  const ids = new Set(itemIds);
  return book.students.reduce(
    (acc, summary) => acc + summary.scores.filter((score) => ids.has(score.component_id) && score.raw_points != null).length,
    0,
  );
}

function kindOptions(selected) {
  return [...new Set([...KINDS, selected ?? KINDS[0]])].map((kind) => `<option value="${kind}" ${kind === selected ? "selected" : ""}>${kind}</option>`).join("");
}

function categoryFields(category) {
  return `
    <label>Tipo <select name="kind" required>${kindOptions(category?.kind)}</select></label>
    <label>Nombre <input name="name" required value="${escapeHtml(category?.name ?? "")}" placeholder="Preguntas" /></label>
    <label class="equal-only">Total <input name="total_points" type="number" min="0.01" step="any" value="${category ? Number(category.total_points.toFixed(9)) : ""}" data-exact="${category?.total_points ?? ""}" placeholder="30" ${category?.equal_items ? "" : "disabled"} /></label>
    <label><input name="equal_items" type="checkbox" ${category?.equal_items ? "checked" : ""} data-equal-toggle /> Ítems iguales</label>
    <label>Mínimo % <input name="min_pct" type="number" min="0" max="100" step="any" value="${category?.min_pct ?? ""}" placeholder="Sin mínimo" /></label>
  `;
}

export function practiceOptions({ course, linked }, selected, kind = "informe") {
  const linkable = (practice) => (kind === "informe"
    ? practice.status === "publicada" && !linked.has(practice.id)
    : practice.status === "publicada" || practice.status === "archivada");
  const practices = (course?.practices ?? []).filter((practice) => practice.id === selected || linkable(practice));
  if (selected && !practices.some((practice) => practice.id === selected)) {
    practices.push({ id: selected, name: state.practices.find((practice) => practice.id === selected)?.name ?? "Práctica deshabilitada" });
  }
  return [`<option value="" ${selected ? "" : "selected"}>Sin práctica</option>`, ...practices.map(
    (practice) => `<option value="${escapeHtml(practice.id)}" ${practice.id === selected ? "selected" : ""}>${escapeHtml(practice.name)}</option>`,
  )].join("");
}

function itemFields(category, item, schema) {
  return `
    <label>Nombre <input name="name" required value="${escapeHtml(item?.name ?? "")}" placeholder="Pregunta 1" /></label>
    <label>Sobre <input name="max_points" type="number" required min="0.01" step="any" value="${item?.max_points ?? ""}" placeholder="10" /></label>
    ${category.equal_items
      ? `<p class="submission-meta">Aporta ${format(item ? item.weight_points : category.total_points / (category.items.length + 1))}</p>`
      : `<label>Aporte <input name="weight_points" type="number" required min="0.01" step="any" value="${item ? Number(item.weight_points.toFixed(9)) : ""}" data-exact="${item?.weight_points ?? ""}" placeholder="5" /></label>`}
    ${category.kind === "informe" || category.kind === "pregunta" ? `<label>Práctica <select name="practice_id">${practiceOptions(schema, item?.practice_id, category.kind)}</select></label>` : ""}
  `;
}

function renderSchemaCategory(category, schema) {
  return `
    <article class="grade-category" data-category-id="${escapeHtml(category.id)}">
      <form class="grade-schema-row" data-category-edit="${escapeHtml(category.id)}">
        ${categoryFields(category)}
        <div class="detail-actions">
          <p class="submission-meta">${category.equal_items ? `Total ${format(category.total_points)}` : `Suma de aportes: ${format(category.total_points)}`}</p>
          <button type="submit">Guardar</button>
          <button type="button" class="btn-danger" data-category-delete="${escapeHtml(category.id)}">Borrar categoría</button>
        </div>
      </form>
      ${category.items
        .map(
          (item) => `
            <form class="grade-schema-row grade-schema-item" data-item-edit="${escapeHtml(item.id)}" data-category-id="${escapeHtml(category.id)}">
              ${itemFields(category, item, schema)}
              <div class="detail-actions">
                <button type="submit">Guardar</button>
                <button type="button" class="btn-danger" data-item-delete="${escapeHtml(item.id)}">Borrar</button>
              </div>
            </form>
          `,
        )
        .join("")}
      <form class="grade-schema-row grade-schema-item" data-item-create data-category-id="${escapeHtml(category.id)}">
        ${itemFields(category, null, schema)}
        <div class="detail-actions"><button type="submit">Agregar ítem</button></div>
      </form>
    </article>
  `;
}

function schemaFormKey(form) {
  if (form.dataset.listForm) return `list:${form.dataset.listForm}:${form.dataset.courseId}`;
  if (form.dataset.categoryEdit) return `category:${form.dataset.categoryEdit}`;
  if (form.dataset.itemEdit) return `item:${form.dataset.itemEdit}`;
  if (form.hasAttribute("data-item-create")) return `new-item:${form.dataset.categoryId}`;
  return `${form.id}:${form.dataset.courseId}`;
}

const minimumValue = (value) => (value === "" ? null : Number(value));

export function changedMinimum(field) {
  const value = minimumValue(field.value);
  return value === minimumValue(field.defaultValue) ? {} : { min_pct: value };
}

export function schemaNumber(field) {
  return Number(field.dataset.exact && !edited(field) ? field.dataset.exact : field.value);
}

function schemaDrafts(sent) {
  return new Map(
    [...gradeSchema.querySelectorAll("form")]
      .filter((form) => !sent.includes(form) && !form.dataset.listForm)
      .map((form) => [
        schemaFormKey(form),
        [...form.elements].filter((field) => field.name && !field.validity.badInput && edited(field)).map((field) => [field.name, field.type === "checkbox" ? field.checked : field.value]),
      ]),
  );
}

function restoreSchemaDrafts(drafts) {
  gradeSchema.querySelectorAll("form").forEach((form) => {
    (drafts.get(schemaFormKey(form)) ?? []).forEach(([name, value]) => {
      const field = form.elements[name];
      if (!field) return;
      if (typeof value === "boolean") field.checked = value;
      else field.value = value;
    });
    if (form.elements.total_points) form.elements.total_points.disabled = !form.elements.equal_items.checked;
  });
}

function currentBook(book) {
  return state.gradebooks.find((item) => item.course.id === book.course.id) ?? book;
}

function renderSchema(book, sentKeys) {
  const sent = [...gradeSchema.querySelectorAll("form")].filter((form) => sentKeys.has(schemaFormKey(form)));
  const drafts = schemaDrafts(sent);
  const listDrafts = courseListDrafts([...gradeSchema.querySelectorAll("form[data-dirty]")].filter((form) => !sent.includes(form)), book.course.id);
  const course = state.academic.courses.find((item) => item.id === book.course.id);
  const reportItems = book.categories.filter((category) => category.kind === "informe").flatMap((category) => category.items);
  const schema = { course, linked: new Set(reportItems.map((item) => item.practice_id).filter(Boolean)) };
  if (!course?.can_manage) {
    gradeSchema.innerHTML = "";
    gradeSchema.classList.add("hidden");
    return;
  }
  gradeSchema.classList.remove("hidden");
  const practices = course.practices.filter((practice) => practice.status === "publicada");
  const table = drawGradeTable(gradeSchema, book, practices, { folds: state.folds, submitted: sent.find((form) => form.id === "grade-table-form") });
  gradeSchema.innerHTML = `
    <h3>Esquema de calificación</h3>
    ${publishedNotice(book)}
    ${table.html}
    ${book.categories.map((category) => renderSchemaCategory(category, schema)).join("") || `<p class="submission-meta">Todavía no hay categorías.</p>`}
    <h4>Nueva categoría</h4>
    <form id="grade-category-form" class="grade-schema-row" data-course-id="${escapeHtml(book.course.id)}">
      ${categoryFields(null)}
      <div class="detail-actions"><button type="submit">Crear categoría</button></div>
    </form>
    ${listEditor("scale", listDrafts.get("scale") ?? book.scale, book.course.id)}
    ${listEditor("outcomes", listDrafts.get("outcomes") ?? book.outcomes, book.course.id)}
  `;
  restoreSchemaDrafts(drafts);
  wireFolds(gradeSchema, state.folds);
  wireGradeTable(gradeSchema, book, practices, table.state, async (request, form) => {
    if (book.course.results_published && !window.confirm(`${PUBLISHED_NOTICE} ¿Guardar el esquema?`)) return;
    await schemaAction(() => reloadIfRejected(() => putJson(`/api/grades/courses/${encodeURIComponent(book.course.id)}/items`, request)), "Esquema guardado", form);
  });
  gradeSchema.querySelectorAll("[data-list-form]").forEach((form) => {
    if (listDrafts.has(form.dataset.listForm)) form.dataset.dirty = "1";
    wireListForm(book, form);
  });
  gradeSchema.querySelectorAll("[data-equal-toggle]").forEach((toggle) => {
    toggle.addEventListener("change", () => {
      toggle.form.elements.total_points.disabled = !toggle.checked;
    });
  });
  const categoryPayload = (form) => {
    const data = new FormData(form);
    const equal = data.has("equal_items");
    return {
      kind: data.get("kind"),
      name: data.get("name"),
      equal_items: equal,
      total_points: equal && data.get("total_points") !== "" ? schemaNumber(form.elements.total_points) : null,
      ...changedMinimum(form.elements.min_pct),
    };
  };
  const itemPayload = (form) => {
    const data = new FormData(form);
    return {
      name: data.get("name"),
      max_points: Number(data.get("max_points")),
      weight_points: data.has("weight_points") ? schemaNumber(form.elements.weight_points) : null,
      ...(data.has("practice_id") && { practice_id: data.get("practice_id") || null }),
    };
  };
  const onSubmit = (selector, action, message) => {
    gradeSchema.querySelectorAll(selector).forEach((form) => {
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const relinked = confirmRelink(book, form);
        const retyped = relinked == null ? null : confirmKindChange(book, form);
        if (retyped == null) return;
        const minimum = form.elements.min_pct;
        if (book.course.results_published && minimum && "min_pct" in changedMinimum(minimum) && !window.confirm(`${PUBLISHED_NOTICE} ¿Guardar el mínimo de la categoría?`)) return;
        schemaAction(() => action(form, relinked + retyped), message, form);
      });
    });
  };
  onSubmit("#grade-category-form", (form) => postJson("/api/grades/categories", { course_id: book.course.id, ...categoryPayload(form) }), "Categoría creada");
  onSubmit("[data-category-edit]", (form, expected) => putJson(`/api/grades/categories/${encodeURIComponent(form.dataset.categoryEdit)}`, { ...categoryPayload(form), expected_scores: expected }), "Categoría guardada");
  onSubmit("[data-item-create]", (form) => postJson("/api/grades/components", { category_id: form.dataset.categoryId, ...itemPayload(form) }), "Ítem creado");
  onSubmit("[data-item-edit]", (form, expected) => putJson(`/api/grades/components/${encodeURIComponent(form.dataset.itemEdit)}`, { ...itemPayload(form), expected_scores: expected }), "Ítem guardado");

  gradeSchema.querySelectorAll("[data-category-delete]").forEach((button) => {
    button.addEventListener("click", () => {
      const category = book.categories.find((item) => item.id === button.dataset.categoryDelete);
      const notes = scoreCount(currentBook(book), category.items.map((item) => item.id));
      const published = book.course.results_published && category.min_pct != null;
      deleteSchema(`/api/grades/categories/${encodeURIComponent(category.id)}`, `la categoría "${category.name}" y sus ítems`, notes, "Categoría borrada", published, affectsAttendance(book, category.items));
    });
  });
  gradeSchema.querySelectorAll("[data-item-delete]").forEach((button) => {
    button.addEventListener("click", () => {
      const item = gradeItems(book).find((entry) => entry.id === button.dataset.itemDelete);
      deleteSchema(`/api/grades/components/${encodeURIComponent(item.id)}`, `el ítem "${item.name}"`, scoreCount(currentBook(book), [item.id]), "Ítem borrado", false, affectsAttendance(book, [item]));
    });
  });
}

function reportNoteCount(book, itemIds) {
  const ids = new Set(itemIds);
  return currentBook(book).students.reduce(
    (acc, summary) => acc + summary.scores.filter((score) => ids.has(score.component_id) && score.source === "informe").length,
    0,
  );
}

export const ATTENDANCE_NOTICE = "La asistencia a esa práctica se recalcula con los registros restantes.";

const confirmed = (notes, question) => (notes === 0 || window.confirm(question) ? notes : null);

export function confirmRelink(book, form) {
  const item = form.dataset.itemEdit && gradeItems(book).find((entry) => entry.id === form.dataset.itemEdit);
  const practice = form.elements.practice_id?.value;
  if (!item?.practice_id || practice === item.practice_id) return 0;
  const kind = book.categories.find((category) => category.items.includes(item))?.kind;
  if (kind === "pregunta") {
    if (scoreCount(currentBook(book), [item.id]) === 0) return 0;
    return window.confirm(
      `¿${practice ? "Cambiar" : "Quitar"} la práctica de "${item.name}"? ${ATTENDANCE_NOTICE}`,
    ) ? 0 : null;
  }
  if (kind !== "informe") return 0;
  if (!practice) {
    const report = reportNoteCount(book, [item.id]);
    return confirmed(report, `¿Desvincular "${item.name}" de su práctica? Se ${report === 1 ? "borra 1 nota" : `borran ${report} notas`} del informe.`);
  }
  const notes = scoreCount(currentBook(book), [item.id]);
  return confirmed(notes, `¿Cambiar la práctica de "${item.name}"? Se reemplazan sus ${notes} ${notes === 1 ? "nota" : "notas"} por las del informe de la nueva práctica.`);
}

export function confirmKindChange(book, form) {
  const category = form.dataset.categoryEdit && book.categories.find((entry) => entry.id === form.dataset.categoryEdit);
  if (category?.kind === "pregunta" && form.elements.kind.value !== "pregunta") {
    const questions = category.items.filter((item) => item.practice_id).length;
    if (questions === 0) return 0;
    return window.confirm(
      `¿Cambiar el tipo de "${category.name}"? ${questions === 1 ? "1 ítem deja de estar vinculado" : `${questions} ítems dejan de estar vinculados`} a su práctica y sus notas dejan de contar para la asistencia.`,
    ) ? 0 : null;
  }
  if (category?.kind !== "informe" || form.elements.kind.value === "informe") return 0;
  const linked = category.items.filter((item) => item.practice_id).length;
  const notes = reportNoteCount(book, category.items.map((item) => item.id));
  if (linked === 0 && notes === 0) return 0;
  return window.confirm(
    `¿Cambiar el tipo de "${category.name}"? ${linked === 1 ? "1 ítem deja de estar vinculado" : `${linked} ítems dejan de estar vinculados`} a su práctica y se ${notes === 1 ? "borra 1 nota" : `borran ${notes} notas`} del informe.`,
  ) ? notes : null;
}

function deleteSchema(url, what, notes, message, published = false, attendance = false) {
  if (!window.confirm(deleteQuestion(what, notes, published, attendance))) return;
  schemaAction(() => reloadIfRejected(() => deleteJson(`${url}?expected_scores=${notes}`)), message);
}

export function deleteQuestion(what, notes, published = false, attendance = false) {
  const lost = notes === 0 ? "No tiene notas cargadas." : `Se pierden ${notes} ${notes === 1 ? "nota cargada" : "notas cargadas"}.`;
  return `${published ? `${PUBLISHED_NOTICE} ` : ""}¿Borrar ${what}? ${lost}${attendance ? ` ${ATTENDANCE_NOTICE}` : ""}`;
}

export function affectsAttendance(book, items) {
  const linked = items.filter((item) => item.practice_id && book.categories.find((category) => category.items.includes(item))?.kind === "pregunta");
  return linked.length > 0 && scoreCount(currentBook(book), linked.map((item) => item.id)) > 0;
}

async function reloadIfRejected(write) {
  const { side, parked } = state;
  try {
    await write();
  } catch (error) {
    await loadGrades(side).then(() => renderGradebookAdmin({ typed: state.parked !== parked })).catch(() => {});
    throw error;
  }
}

async function schemaAction(action, message, submitted = null) {
  const { side, parked } = state;
  await withGradeError(async () => {
    await action();
    if (submitted) savedElsewhere.add(schemaFormKey(submitted));
    try {
      await loadGrades(side);
    } catch {
      lockGradeTable(gradeSchema, sideData(side).gradebooks);
      throw new Error(RELOAD_FAILED);
    }
    renderGradebookAdmin({ typed: state.parked !== parked });
    gradeStatus.textContent = message;
  });
}

const gradebookExport = document.querySelector("#gradebook-export");
gradebookExport.addEventListener("click", () =>
  whileDisabled(gradebookExport, async () => {
    await Promise.all([gradeSavesSettled(), attendanceSavesSettled()]);
    await downloadFile(courseExportUrl(state.highlightedCourseId, "libreta"));
  }).catch(showError),
);

const gradebookExportPdf = document.querySelector("#gradebook-export-pdf");
gradebookExportPdf.addEventListener("click", () => downloadGradebookPdf(gradebookExportPdf, state.highlightedCourseId).catch(showError));

const savedElsewhere = new Set();

gradeSchema.addEventListener("input", ({ target }) => target.form && savedElsewhere.delete(schemaFormKey(target.form)));

export function redrawGradebookAdmin() {
  renderGradebookAdmin({ typed: true });
}

export function renderGradebookAdmin({ typed = false } = {}) {
  if (state.side === "take") return;
  gradebookExport.classList.toggle("hidden", state.gradebooks.length === 0);
  gradebookExportPdf.classList.toggle("hidden", state.gradebooks.length === 0);
  if (state.gradebooks.length === 0) {
    gradeSchema.classList.add("hidden");
    teacherGradebook.innerHTML = `<section class="detail-empty">No hay cursos cargados.</section>`;
    delete teacherGradebook.dataset.courseId;
    return;
  }

  const selectedId = state.highlightedCourseId || gradebookCourseFilter.value || state.gradebooks[0].course.id;
  const book = state.gradebooks.find((item) => item.course.id === selectedId) ?? state.gradebooks[0];
  gradebookCourseFilter.value = book.course.id;
  state.highlightedCourseId = book.course.id;
  const drawSchema = () => renderSchema(book, savedElsewhere);
  if (typed) keepTyped(gradeSchema, drawSchema, teacherGradebook);
  else drawSchema();
  savedElsewhere.clear();
  if (typed && teacherGradebook.dataset.courseId === book.course.id && typingInGrid()) return;
  teacherGradebook.dataset.courseId = book.course.id;

  const items = gradeItems(book);
  if (items.length === 0) {
    teacherGradebook.innerHTML = `
      <section class="detail-empty">
        ${state.academic.courses.find((course) => course.id === book.course.id)?.can_manage
          ? `Armá el esquema de calificación de ${escapeHtml(book.course.name)} antes de cargar notas.`
          : `${escapeHtml(book.course.name)} todavía no tiene esquema de calificación: lo arma quien administra el curso.`}
      </section>
      ${publishedNotice(book)}
    `;
    return;
  }

  teacherGradebook.innerHTML = `
    <section class="grade-course">
      <div>
        <h3>${escapeHtml(book.course.name)} (${escapeHtml(book.course.term)})</h3>
        <p class="submission-meta">${items.length} ítems - ${book.students.length} estudiantes</p>
      </div>
      ${publishedNotice(book)}
      ${renderGradeGrid(book)}
    </section>
  `;

  teacherGradebook.querySelectorAll(".grade-input").forEach((input) => {
    input.addEventListener("change", () => saveGradeInput(input));
  });

  if (state.highlightedStudentId) {
    teacherGradebook
      .querySelector(`[data-student-id="${CSS.escape(state.highlightedStudentId)}"]`)
      ?.scrollIntoView({ block: "center", behavior: "smooth" });
  }
}

function itemHint(item) {
  return `sobre ${format(item.max_points)} · aporta ${format(item.weight_points)}`;
}

function categoryTotalText(summary, categoryId) {
  const total = summary.totals_by_category.find((entry) => entry.category_id === categoryId);
  return total ? totalText(total.points, total.possible, total.pct) : "-";
}

function renderGradeGrid(book) {
  const categories = book.categories.filter((category) => category.items.length > 0);
  return `
    <div class="data-table-wrap">
      <table class="data-table gradebook-grid">
        <thead>
          <tr>
            <th rowspan="2" class="grade-student-col">Estudiante</th>
            ${categories.map((category) => `<th colspan="${category.items.length + 1}" class="grade-category-head">${escapeHtml(category.name)}</th>`).join("")}
            <th rowspan="2" class="grade-total-col">Total</th>
            <th rowspan="2">Nota</th>
            ${book.outcomes.length ? `<th rowspan="2">Estado</th>` : ""}
          </tr>
          <tr>
            ${categories
              .map(
                (category) => `
                  ${category.items.map((item) => `<th title="${itemHint(item)}">${escapeHtml(item.name)}<small>${itemHint(item)}</small></th>`).join("")}
                  <th class="grade-subtotal">Subtotal</th>
                `,
              )
              .join("")}
          </tr>
        </thead>
        <tbody>
          ${book.students.map((summary) => renderGradeRow(book, categories, summary)).join("")}
        </tbody>
      </table>
    </div>
  `;
}

function renderGradeRow(book, categories, summary) {
  return `
    <tr class="${summary.student.id === state.highlightedStudentId ? "highlighted" : ""}" data-student-id="${escapeHtml(summary.student.id)}" data-grade-card="${escapeHtml(`${book.course.id}|${summary.student.id}`)}">
      <th scope="row" class="grade-student-col">${escapeHtml(summary.student.display_name)}<small>${escapeHtml(summary.student.email)}</small></th>
      ${categories
        .map(
          (category) => `
            ${category.items
              .map((item) => {
                const score = summary.scores.find((entry) => entry.component_id === item.id);
                return `<td>${gradeInput(summary, item, score, `${item.name}: ${itemHint(item)}`)}</td>`;
              })
              .join("")}
            <td class="grade-subtotal" data-category-total="${escapeHtml(category.id)}">${categoryTotalText(summary, category.id)}</td>
          `,
        )
        .join("")}
      <td class="grade-total" data-grade-total>${totalText(summary.total_points, summary.total_possible, summary.total_pct)}</td>
      <td data-grade-scale>${scaleCell(summary, !book.outcomes.length)}</td>
      ${book.outcomes.length ? `<td data-grade-outcome>${outcomeCell(summary)}</td>` : ""}
    </tr>
  `;
}

function earnedText(normalized, weight) {
  return `${format(normalized ?? 0)} / ${format(weight)}`;
}

function gradeTitle(hint, normalized, weight) {
  return `${hint} · lleva ${earnedText(normalized, weight)}`;
}

function gradeInput(summary, item, score, hint = "") {
  const title = hint && gradeTitle(hint, score?.normalized_points, item.weight_points);
  return `<input class="grade-input" type="number" min="0" max="${item.max_points}" step="any"
        value="${score?.raw_points ?? ""}" ${hint ? `data-grade-hint="${escapeHtml(hint)}" title="${escapeHtml(title)}" aria-label="${escapeHtml(`${summary.student.display_name}, ${hint}`)}"` : ""}
        data-component-id="${escapeHtml(item.id)}"
        data-student-id="${escapeHtml(summary.student.id)}" /><small class="grade-source" title="Nota copiada de la revisión aprobada del informe" ${score?.source === "informe" ? "" : "hidden"}>del informe</small>`;
}

export function renderGradeFields(book, summary) {
  return book.categories
    .filter((category) => category.items.length > 0)
    .map(
      (category) => `
        <div class="grade-category-fields">
          <h5>${escapeHtml(category.name)}</h5>
          <div class="student-grade-fields">
            ${category.items.map((item) => renderGradeField(summary, item)).join("")}
          </div>
        </div>
      `,
    )
    .join("");
}

function renderGradeField(summary, item) {
  const score = summary.scores.find((entry) => entry.component_id === item.id);
  return `
    <label class="grade-field">
      <span>${escapeHtml(item.name)}</span>
      <small>${itemHint(item)}</small>
      ${gradeInput(summary, item, score)}
      <div class="submission-meta">${earnedText(score?.normalized_points, item.weight_points)}</div>
    </label>
  `;
}

export function studentPointsText(totals) {
  return totals ? `${format(totals.points)} / ${format(totals.possible)}` : "-";
}

export function refreshGradeTotals(courseId, studentId, saved, submitted) {
  const book = state.gradebooks.find((item) => item.course.id === courseId);
  const summary = book?.students.find((item) => item.student.id === studentId);
  if (!summary) return;
  document.querySelectorAll(`[data-grade-card="${CSS.escape(`${courseId}|${studentId}`)}"]`).forEach((card) => {
    card.querySelector("[data-grade-total]").textContent = totalText(summary.total_points, summary.total_possible, summary.total_pct);
    const metrics = card.querySelector(".metrics");
    if (metrics) metrics.outerHTML = renderKindTotals(summary);
    const withOutcome = book.outcomes.length > 0;
    card.querySelectorAll("[data-grade-scale]").forEach((cell) => {
      cell.innerHTML = scaleCell(summary, !withOutcome);
    });
    card.querySelectorAll("[data-grade-outcome]").forEach((cell) => {
      cell.innerHTML = outcomeCell(summary);
    });
    card.querySelectorAll("[data-grade-judgment]").forEach((element) => {
      element.innerHTML = judgmentHtml(summary, withOutcome);
    });
    card.querySelectorAll("[data-category-total]").forEach((cell) => {
      cell.textContent = categoryTotalText(summary, cell.dataset.categoryTotal);
    });
    card.querySelectorAll(".grade-input").forEach((input) => {
      const score = summary.scores.find((entry) => entry.component_id === input.dataset.componentId);
      if (!score) return;
      input.defaultValue = String(score.raw_points ?? "");
      if (input === saved && input.value === submitted) input.value = input.defaultValue;
      input.nextElementSibling.hidden = score.source !== "informe";
      const meta = input.closest(".grade-field")?.querySelector(".submission-meta");
      if (meta) meta.textContent = earnedText(score.normalized_points, score.weight_points);
      if (input.dataset.gradeHint) input.title = gradeTitle(input.dataset.gradeHint, score.normalized_points, score.weight_points);
    });
  });
  document.querySelectorAll(`[data-student-points="${CSS.escape(studentId)}"]`).forEach((element) => {
    element.textContent = studentPointsText(studentTotals(state.gradebooks, studentId));
  });
}

const savingGrades = new Set();

const typingInGrid = (active = document.activeElement) =>
  Boolean(active?.matches?.("input, select, textarea")) && teacherGradebook.contains(active);

export function gradebookIdle(active = document.activeElement) {
  return savingGrades.size === 0 && !typingInGrid(active);
}

export function gradeSavesSettled() {
  return Promise.allSettled([...savingGrades]);
}

export async function saveGradeInput(input) {
  const saving = saveGrade(input);
  savingGrades.add(saving);
  try {
    await saving;
  } finally {
    savingGrades.delete(saving);
  }
}

async function saveGrade(input) {
  if (input.validity.badInput) {
    input.value = input.defaultValue;
    input.setCustomValidity("La nota no es un número válido: no se guardó.");
    input.reportValidity();
    input.addEventListener("input", () => input.setCustomValidity(""), { once: true });
    return;
  }
  const { side } = state;
  const submitted = input.value;
  const cleared = submitted === "";
  const courseId = state.gradebooks.find((book) => gradeItems(book).some((item) => item.id === input.dataset.componentId))?.course.id;
  await withGradeError(async () => {
    try {
      await postJson("/api/grades/scores", {
        component_id: input.dataset.componentId,
        student_id: input.dataset.studentId,
        raw_points: cleared ? null : Number(submitted),
      });
    } catch (error) {
      if (input.value === submitted) input.value = input.defaultValue;
      showToast(error.message, "error");
      error.toasted = true;
      throw error;
    }
    input.defaultValue = submitted;
    const books = await loadGrades(side);
    refreshGradeTotals(courseId, input.dataset.studentId, input, submitted);
    const restored = cleared && books
      .find((book) => book.course.id === courseId)
      ?.students.find((summary) => summary.student.id === input.dataset.studentId)
      ?.scores.find((score) => score.component_id === input.dataset.componentId)?.source === "informe";
    reportGrade(restored ? "Se restauró la nota del informe" : cleared ? "Nota borrada" : "Nota guardada");
  });
}

function reportGrade(message, kind = "info", toasted = false) {
  gradeStatus.textContent = message;
  if (!toasted && !document.querySelector("#gradebook-view")?.classList.contains("active")) showToast(message, kind);
}

export async function withGradeError(action) {
  try {
    gradeStatus.textContent = "";
    await action();
  } catch (error) {
    reportGrade(error.message, "error", error.toasted);
  }
}

export function studentSheetContent(section, user) {
  return insertAfterTitle(domToPdf(section), { text: pdfText(`Alumno: ${user.display_name}`), margin: [0, 0, 0, 3] });
}

export function renderStudentGrades() {
  if (teacherView(state)) return;
  const books = state.gradebooks.filter((book) => book.students.length > 0);
  studentGrades.innerHTML = books.length
    ? books
        .map((book) => {
          const summary = book.students[0];
          return `
            <section class="grade-course">
              <div class="student-grade-head">
                <h3>${escapeHtml(book.course.name)} (${escapeHtml(book.course.term)})</h3>
                <div class="grade-total">${totalText(summary.total_points, summary.total_possible, summary.total_pct)}</div>
                <button type="button" data-grade-pdf="${escapeHtml(book.course.id)}" data-pdf-skip>Descargar PDF</button>
              </div>
              ${book.course.results_published ? `<p class="grade-judgment">${judgmentHtml(summary, book.outcomes.length > 0)}</p>` : ""}
              ${renderKindTotals(summary)}
              ${summary.scores.length ? renderStudentGradeTable(summary) : `<p class="submission-meta">Todavía no hay ítems evaluables.</p>`}
              <h4>Asistencia</h4>
              ${studentAttendanceHtml(book, summary)}
            </section>
          `;
        })
        .join("")
    : `<section class="detail-empty">No estás inscripto en ningún curso.</section>`;
  studentGrades.querySelectorAll("[data-grade-pdf]").forEach((button) => {
    const { course } = books.find((book) => book.course.id === button.dataset.gradePdf);
    const build = () =>
      pdfDocument({ title: "Notas", header: `${course.name} (${course.term})`, content: studentSheetContent(button.closest(".grade-course"), state.user) });
    const name = pdfFileName("notas", pdfText(state.user.display_name), pdfText(course.name), pdfText(course.term));
    button.addEventListener("click", () => downloadPdf(button, build, name).catch(showError));
  });
}

gradebookCourseFilter.addEventListener("change", () => {
  state.highlightedCourseId = gradebookCourseFilter.value;
  renderGradebookAdmin();
});
