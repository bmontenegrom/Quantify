import { state } from "./state.js";
import {
  gradebookCourseFilter, teacherGradebook, gradeStatus, gradeSchema, studentGrades,
} from "./dom.js";
import { fetchJson, postJson, putJson, deleteJson } from "./api.js";
import { escapeHtml, format, pct, canReview, studentTotals } from "./lib.js";
import { showToast } from "./toast.js";

const KINDS = ["pregunta", "informe", "parcial", "examen", "concepto", "otro"];

export async function loadGrades() {
  state.gradebooks = await fetchJson("/api/grades");
  if (canReview(state.user)) renderGradeCourseOptions();
}

export function renderGradeCourseOptions() {
  gradebookCourseFilter.innerHTML = state.academic.courses
    .map((course) => `<option value="${escapeHtml(course.id)}">${escapeHtml(course.name)} (${escapeHtml(course.term)})${course.active === false ? " (archivado)" : ""}</option>`)
    .join("");
}

export function gradeItems(book) {
  return book.categories.flatMap((category) => category.items);
}

export function totalText(points, possible, percent) {
  return `${format(points)} / ${format(possible)}${percent == null ? "" : ` (${pct(percent)})`}`;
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
  `;
}

function practiceOptions({ course, linked }, selected) {
  const practices = (course?.practices ?? []).filter(
    (practice) => practice.id === selected || (practice.status === "publicada" && !linked.has(practice.id)),
  );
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
    ${category.kind === "informe" ? `<label>Práctica <select name="practice_id">${practiceOptions(schema, item?.practice_id)}</select></label>` : ""}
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
  if (form.dataset.categoryEdit) return `category:${form.dataset.categoryEdit}`;
  if (form.dataset.itemEdit) return `item:${form.dataset.itemEdit}`;
  if (form.hasAttribute("data-item-create")) return `new-item:${form.dataset.categoryId}`;
  return `${form.id}:${form.dataset.courseId}`;
}

function edited(field) {
  if (field.type === "checkbox") return field.checked !== field.defaultChecked;
  if (field.tagName === "SELECT") return !field.selectedOptions[0]?.defaultSelected;
  return field.value !== field.defaultValue;
}

export function schemaNumber(field) {
  return Number(field.dataset.exact && !edited(field) ? field.dataset.exact : field.value);
}

function schemaDrafts(submitted) {
  return new Map(
    [...gradeSchema.querySelectorAll("form")]
      .filter((form) => form !== submitted)
      .map((form) => [
        schemaFormKey(form),
        [...form.elements].filter((field) => field.name && edited(field)).map((field) => [field.name, field.type === "checkbox" ? field.checked : field.value]),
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

function renderSchema(book, submitted) {
  const drafts = schemaDrafts(submitted);
  const course = state.academic.courses.find((item) => item.id === book.course.id);
  const schema = { course, linked: new Set(gradeItems(book).map((item) => item.practice_id).filter(Boolean)) };
  if (!course?.can_manage) {
    gradeSchema.innerHTML = "";
    gradeSchema.classList.add("hidden");
    return;
  }
  gradeSchema.classList.remove("hidden");
  gradeSchema.innerHTML = `
    <h3>Esquema de calificación</h3>
    ${book.categories.map((category) => renderSchemaCategory(category, schema)).join("") || `<p class="submission-meta">Todavía no hay categorías.</p>`}
    <h4>Nueva categoría</h4>
    <form id="grade-category-form" class="grade-schema-row" data-course-id="${escapeHtml(book.course.id)}">
      ${categoryFields(null)}
      <div class="detail-actions"><button type="submit">Crear categoría</button></div>
    </form>
  `;
  restoreSchemaDrafts(drafts);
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
      deleteSchema(`/api/grades/categories/${encodeURIComponent(category.id)}`, `la categoría "${category.name}" y sus ítems`, notes, "Categoría borrada");
    });
  });
  gradeSchema.querySelectorAll("[data-item-delete]").forEach((button) => {
    button.addEventListener("click", () => {
      const item = gradeItems(book).find((entry) => entry.id === button.dataset.itemDelete);
      deleteSchema(`/api/grades/components/${encodeURIComponent(item.id)}`, `el ítem "${item.name}"`, scoreCount(currentBook(book), [item.id]), "Ítem borrado");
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

const confirmed = (notes, question) => (notes === 0 || window.confirm(question) ? notes : null);

export function confirmRelink(book, form) {
  const item = form.dataset.itemEdit && gradeItems(book).find((entry) => entry.id === form.dataset.itemEdit);
  const practice = form.elements.practice_id?.value;
  if (!item?.practice_id || practice === item.practice_id) return 0;
  if (!practice) {
    const report = reportNoteCount(book, [item.id]);
    return confirmed(report, `¿Desvincular "${item.name}" de su práctica? Se ${report === 1 ? "borra 1 nota" : `borran ${report} notas`} del informe.`);
  }
  const notes = scoreCount(currentBook(book), [item.id]);
  return confirmed(notes, `¿Cambiar la práctica de "${item.name}"? Se reemplazan sus ${notes} ${notes === 1 ? "nota" : "notas"} por las del informe de la nueva práctica.`);
}

export function confirmKindChange(book, form) {
  const category = form.dataset.categoryEdit && book.categories.find((entry) => entry.id === form.dataset.categoryEdit);
  if (category?.kind !== "informe" || form.elements.kind.value === "informe") return 0;
  const linked = category.items.filter((item) => item.practice_id).length;
  const notes = reportNoteCount(book, category.items.map((item) => item.id));
  if (linked === 0 && notes === 0) return 0;
  return window.confirm(
    `¿Cambiar el tipo de "${category.name}"? ${linked === 1 ? "1 ítem deja de estar vinculado" : `${linked} ítems dejan de estar vinculados`} a su práctica y se ${notes === 1 ? "borra 1 nota" : `borran ${notes} notas`} del informe.`,
  ) ? notes : null;
}

function deleteSchema(url, what, notes, message) {
  if (!confirmDelete(what, notes)) return;
  schemaAction(async () => {
    try {
      await deleteJson(`${url}?expected_scores=${notes}`);
    } catch (error) {
      await loadGrades();
      renderGradebookAdmin();
      throw error;
    }
  }, message);
}

function confirmDelete(what, notes) {
  const lost = notes === 0 ? "No tiene notas cargadas." : `Se pierden ${notes} ${notes === 1 ? "nota cargada" : "notas cargadas"}.`;
  return window.confirm(`¿Borrar ${what}? ${lost}`);
}

async function schemaAction(action, message, submitted = null) {
  await withGradeError(async () => {
    await action();
    await loadGrades();
    renderGradebookAdmin({ submitted });
    gradeStatus.textContent = message;
  });
}

export function renderGradebookAdmin({ schema = true, submitted = null } = {}) {
  if (state.gradebooks.length === 0) {
    gradeSchema.classList.add("hidden");
    teacherGradebook.innerHTML = `<section class="detail-empty">No hay cursos cargados.</section>`;
    return;
  }

  const selectedId = state.highlightedCourseId || gradebookCourseFilter.value || state.gradebooks[0].course.id;
  const book = state.gradebooks.find((item) => item.course.id === selectedId) ?? state.gradebooks[0];
  gradebookCourseFilter.value = book.course.id;
  state.highlightedCourseId = book.course.id;
  if (schema) renderSchema(book, submitted);

  const items = gradeItems(book);
  if (items.length === 0) {
    teacherGradebook.innerHTML = `
      <section class="detail-empty">
        ${state.academic.courses.find((course) => course.id === book.course.id)?.can_manage
          ? `Armá el esquema de calificación de ${escapeHtml(book.course.name)} antes de cargar notas.`
          : `${escapeHtml(book.course.name)} todavía no tiene esquema de calificación: lo arma quien administra el curso.`}
      </section>
    `;
    return;
  }

  teacherGradebook.innerHTML = `
    <section class="grade-course">
      <div>
        <h3>${escapeHtml(book.course.name)} (${escapeHtml(book.course.term)})</h3>
        <p class="submission-meta">${items.length} ítems - ${book.students.length} estudiantes</p>
      </div>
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

function refreshGradeTotals(courseId, studentId, saved, submitted) {
  const book = state.gradebooks.find((item) => item.course.id === courseId);
  const summary = book?.students.find((item) => item.student.id === studentId);
  if (!summary) return;
  document.querySelectorAll(`[data-grade-card="${CSS.escape(`${courseId}|${studentId}`)}"]`).forEach((card) => {
    card.querySelector("[data-grade-total]").textContent = totalText(summary.total_points, summary.total_possible, summary.total_pct);
    const metrics = card.querySelector(".metrics");
    if (metrics) metrics.outerHTML = renderKindTotals(summary);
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

export async function saveGradeInput(input) {
  if (input.validity.badInput) {
    input.value = input.defaultValue;
    input.setCustomValidity("La nota no es un número válido: no se guardó.");
    input.reportValidity();
    input.addEventListener("input", () => input.setCustomValidity(""), { once: true });
    return;
  }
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
    await loadGrades();
    refreshGradeTotals(courseId, input.dataset.studentId, input, submitted);
    const restored = cleared && state.gradebooks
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

export function renderStudentGrades() {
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
              </div>
              ${renderKindTotals(summary)}
              ${summary.scores.length ? renderStudentGradeTable(summary) : `<p class="submission-meta">Todavía no hay ítems evaluables.</p>`}
            </section>
          `;
        })
        .join("")
    : `<section class="detail-empty">No estás inscripto en ningún curso.</section>`;
}

gradebookCourseFilter.addEventListener("change", () => {
  state.highlightedCourseId = gradebookCourseFilter.value;
  renderGradebookAdmin();
});
