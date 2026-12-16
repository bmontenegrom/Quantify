import { state } from "./state.js";
import {
  gradeCourseSelect, gradebookCourseFilter, teacherGradebook,
  gradeStatus, gradeComponentForm,
} from "./dom.js";
import { fetchJson, postJson } from "./api.js";
import { escapeHtml, format, canReview } from "./lib.js";

export async function loadGrades() {
  state.gradebooks = await fetchJson("/api/grades");
  if (canReview(state.user)) renderGradeCourseOptions();
}

export function renderGradeCourseOptions() {
  const option = (course) =>
    `<option value="${escapeHtml(course.id)}">${escapeHtml(course.name)} (${escapeHtml(course.term)})${course.active === false ? " (archivado)" : ""}</option>`;
  const options = state.academic.courses.map(option).join("");
  gradeCourseSelect.innerHTML = state.academic.courses
    .filter((course) => course.can_manage)
    .map(option)
    .join("");
  gradebookCourseFilter.innerHTML = options;
}

export function gradeItems(book) {
  return book.categories.flatMap((category) =>
    category.items.map((item) => ({ ...item, category: category.name })),
  );
}

export function renderKindTotals(summary) {
  return `
    <div class="metrics">
      ${summary.totals_by_category
        .map(
          (total) => `
            <div class="metric">
              <div class="metric-label">${escapeHtml(total.name)}</div>
              <div class="metric-value">${format(total.points)} / ${format(total.possible)}</div>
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
                  <td>${score.raw_points ?? "-"} / ${format(score.max_points)}</td>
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

export function renderGradebookAdmin() {
  if (state.gradebooks.length === 0) {
    teacherGradebook.innerHTML = `<section class="detail-empty">No hay cursos cargados.</section>`;
    return;
  }

  const selectedId = state.highlightedCourseId || gradebookCourseFilter.value || state.gradebooks[0].course.id;
  const book = state.gradebooks.find((item) => item.course.id === selectedId) ?? state.gradebooks[0];
  gradebookCourseFilter.value = book.course.id;
  state.highlightedCourseId = book.course.id;

  const items = gradeItems(book);
  if (items.length === 0) {
    teacherGradebook.innerHTML = `
      <section class="detail-empty">
        Crea componentes para ${escapeHtml(book.course.name)} antes de cargar notas.
      </section>
    `;
    return;
  }

  teacherGradebook.innerHTML = `
    <section class="grade-course">
      <div>
        <h3>${escapeHtml(book.course.name)} (${escapeHtml(book.course.term)})</h3>
        <p class="submission-meta">${items.length} componentes - ${book.students.length} estudiantes</p>
      </div>
      <div class="student-grade-list">
        ${book.students.map((summary) => renderStudentGradeCard(summary, items)).join("")}
      </div>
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

export function renderStudentGradeCard(summary, components) {
  return `
    <article class="student-grade-card ${summary.student.id === state.highlightedStudentId ? "highlighted" : ""}" data-student-id="${escapeHtml(summary.student.id)}">
      <div class="student-grade-head">
        <div>
          <h4>${escapeHtml(summary.student.display_name)}</h4>
          <p class="submission-meta">${escapeHtml(summary.student.email)}</p>
        </div>
        <div class="grade-total">${format(summary.total_points)} / ${format(summary.total_possible)}</div>
      </div>
      ${renderKindTotals(summary)}
      <div class="student-grade-fields">
        ${components.map((component) => renderGradeField(summary, component)).join("")}
      </div>
    </article>
  `;
}

export function renderGradeField(summary, component) {
  const score = summary.scores.find((item) => item.component_id === component.id);
  return `
    <label class="grade-field">
      <span>${escapeHtml(component.name)}</span>
      <small>${escapeHtml(component.category)} - sobre ${format(component.max_points)} - vale ${format(component.weight_points)}</small>
      <input class="grade-input" type="number" min="0" max="${component.max_points}" step="0.01"
        value="${score?.raw_points ?? ""}"
        data-component-id="${escapeHtml(component.id)}"
        data-student-id="${escapeHtml(summary.student.id)}" />
      <div class="submission-meta">${format(score?.normalized_points ?? 0)} / ${format(component.weight_points)}</div>
    </label>
  `;
}

export async function saveGradeInput(input) {
  if (input.validity.badInput) {
    input.setCustomValidity("La nota no es un número válido: no se guardó.");
    input.reportValidity();
    input.addEventListener("input", () => input.setCustomValidity(""), { once: true });
    return;
  }
  await withGradeError(async () => {
    await postJson("/api/grades/scores", {
      component_id: input.dataset.componentId,
      student_id: input.dataset.studentId,
      raw_points: input.value === "" ? null : Number(input.value),
    });
    await loadGrades();
    renderGradebookAdmin();
    const { renderStudentsPage } = await import("./students.js");
    if (state.activeStudentId) renderStudentsPage();
    gradeStatus.textContent = "Nota guardada";
  });
}

export async function withGradeError(action) {
  try {
    gradeStatus.textContent = "";
    await action();
  } catch (error) {
    gradeStatus.textContent = error.message;
  }
}

gradeComponentForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await withGradeError(async () => {
    const payload = Object.fromEntries(new FormData(gradeComponentForm).entries());
    const book = state.gradebooks.find((item) => item.course.id === payload.course_id);
    let category = book?.categories.find((item) => item.kind === payload.kind && !item.equal_items);
    if (!category) {
      category = await postJson("/api/grades/categories", {
        course_id: payload.course_id,
        kind: payload.kind,
        name: payload.kind.charAt(0).toUpperCase() + payload.kind.slice(1),
        equal_items: false,
      });
    }
    await postJson("/api/grades/components", {
      category_id: category.id,
      name: payload.name,
      max_points: Number(payload.max_points),
      weight_points: Number(payload.weight_points),
    });
    gradeComponentForm.reset();
    await loadGrades();
    renderGradebookAdmin();
    gradeStatus.textContent = "Componente creado";
  });
});

gradebookCourseFilter.addEventListener("change", renderGradebookAdmin);
