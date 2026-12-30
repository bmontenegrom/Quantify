import { ADMIN, TEACHER, apiPost, assert, coursesLoaded, step, withE2E } from "./lib.mjs";

const TAUGHT = "fisica-experimental-i-2026";
const TAKEN_NAME = "Curso que cursa";
const PRACTICE = "p1-estadistica";
const PERSON = { email: "ambos@quantify.local", password: "clave-segura" };
const PERSON_NAME = "Persona Con Ambos Roles";

const DRAWN = {
  submissions: ["#submission-list .submission-item"],
  gradebook: [`#gradebook-course-filter option[value="${TAUGHT}"]`, "#teacher-gradebook > section"],
  attendance: [`#attendance-course option[value="${TAUGHT}"]`, "#attendance-grid .attendance-cell"],
  students: ["#student-directory [data-student-open]"],
  groups: ["#group-directory [data-group-open]"],
  courses: [`#course-catalog [data-course-open][data-course-id="${TAUGHT}"]`],
  users: ["#user-list tbody tr"],
  practices: ["#practice-catalog [data-table-box] tbody tr"],
  instruments: [`#instrument-course-filter option[value="${TAUGHT}"]`, "#instrument-catalog [data-table-box] > *"],
};

const readJson = (page, url) => page.evaluate(async (u) => (await fetch(u)).json(), url);

await withE2E({ port: process.env.E2E_PORT ?? "8242", dbName: "quantify-rol-por-curso.db" }, async ({ login }) => {
  step("admin: inscribe a una cuenta de estudiante y después la pasa a docente de otro curso");
  const { page: admin } = await login(ADMIN, "admin");
  const context = await readJson(admin, "/api/academic/context");
  const institute = context.courses.find((c) => c.id === TAUGHT).institute_id;
  const teacher = context.teachers.find((t) => t.email === TEACHER.email);
  const taken = await apiPost(admin, "/api/academic/courses", { name: TAKEN_NAME, term: "2026", institute_id: institute });
  await apiPost(admin, `/api/academic/courses/${taken.id}/staff`, { user_id: teacher.id, manager: true });
  const group = await apiPost(admin, `/api/academic/courses/${taken.id}/groups`, { name: "Grupo que cursa", subgroup_count: 4 });
  await apiPost(admin, `/api/academic/courses/${taken.id}/practices`, { practice_id: PRACTICE });
  const person = await apiPost(admin, "/api/users", { ...PERSON, display_name: PERSON_NAME, role: "estudiante" });
  await apiPost(admin, `/api/academic/courses/${taken.id}/members`, { user_id: person.id });
  await apiPost(admin, `/api/academic/groups/${group.id}/members`, { user_id: person.id });
  const category = await apiPost(admin, "/api/grades/categories", { course_id: taken.id, kind: "parcial", name: "Parciales", equal_items: true, total_points: 10 });
  const item = await apiPost(admin, "/api/grades/components", { category_id: category.id, name: "Primer parcial", max_points: 10 });
  await apiPost(admin, `/api/users/${person.id}`, { email: PERSON.email, display_name: PERSON_NAME, role: "docente" });
  await apiPost(admin, `/api/academic/institutes/${institute}/staff`, { user_id: person.id });
  await apiPost(admin, `/api/academic/courses/${TAUGHT}/staff`, { user_id: person.id, manager: true });

  step("ambos roles: las pantallas de docente abren y solo muestran el curso donde enseña");
  const { page } = await login(PERSON, "ambos roles");
  await coursesLoaded(page);
  const views = await page.locator(".tab.teacher-only[data-view]:visible").evaluateAll((tabs) => [...new Set(tabs.map((t) => t.dataset.view))]);
  for (const view of ["submissions", "courses", "groups", "gradebook", "students"]) {
    assert(views.includes(view), `debía ver la pantalla ${view}, vi ${views}`);
  }
  for (const view of views) {
    await page.click(`.tab[data-view="${view}"]:visible`);
    assert(DRAWN[view], `falta indicar qué dibuja la pantalla ${view}`);
    await page.waitForSelector(`#${view}-view.active`);
    for (const selector of DRAWN[view]) await page.waitForSelector(selector, { state: "attached" });
    const shown = await page.locator("#app-shell").textContent();
    assert(!shown.includes(TAKEN_NAME), `${view} no debía mostrar el curso que cursa`);
  }

  step("ambos roles: entrega una práctica en el curso que cursa");
  const { quantities } = await readJson(page, `/api/practices/${PRACTICE}/definition?published=true`);
  await apiPost(page, `/api/academic/groups/${group.id}/practice-subgroup`, { practice_id: PRACTICE, subgroup_number: 1 });
  await apiPost(page, "/api/submissions/form", {
    course_id: taken.id,
    group_id: group.id,
    practice_id: PRACTICE,
    measurements: quantities.map((q) => ({
      quantity_id: q.id,
      instrument_id: null,
      scale_id: null,
      values: q.is_given ? [q.default_value ?? 1] : [],
      operator_replicas: q.per_determination ? [[1, 1.01, 0.99], [1.02, 1, 1.01]] : null,
      given_u: null,
    })),
  });

  step("ambos roles: el menú separa los cursos donde enseña de los que cursa");
  const titles = await page.locator(".nav-side-title:visible").allTextContents();
  assert(titles.join() === "Donde enseño,Donde curso", `debía ver los dos títulos, vi ${titles}`);
  const activeTabs = () => page.locator(".tab.active").allTextContents();
  const listed = async (tab, courseId, state = "visible") => {
    const [answer] = await Promise.all([
      page.waitForResponse((r) => new URL(r.url()).pathname === "/api/submissions"),
      page.click(`.tab:text-is("${tab}")`),
    ]);
    const items = await answer.json();
    assert(items.length > 0 && items.every((s) => s.course_id === courseId), `${tab} debía traer solo ${courseId}`);
    await page.waitForFunction(
      (ids) => {
        const drawn = [...document.querySelectorAll("#submission-list .submission-item")].map((el) => el.dataset.id);
        return drawn.length === ids.length && ids.every((id) => drawn.includes(id));
      },
      items.map((s) => s.id),
    );
    assert((await page.locator("#submissions-title").textContent()) === tab, `el título debía ser ${tab}`);
    assert((await activeTabs()).join() === tab, `solo debía estar marcada ${tab}, vi ${await activeTabs()}`);
  };
  await listed("Mis entregas", taken.id);
  await listed("Entregas", TAUGHT);

  await page.click('.tab[data-view="courses"]:visible');
  await page.waitForSelector(DRAWN.courses[0], { state: "attached" });
  const open = await page.locator("#course-catalog [data-course-open]").evaluateAll((items) => [...new Set(items.map((i) => i.dataset.courseId))]);
  assert(open.length === 1 && open[0] === TAUGHT, `solo debía listar el curso donde enseña, vi ${open}`);

  step("ambos roles: corrige una entrega del curso donde enseña");
  const submission = (await readJson(page, "/api/submissions")).find((s) => s.course_id === TAUGHT);
  assert(submission, "debía haber una entrega de demostración para corregir");
  await page.click('.tab.teacher-only[data-view="submissions"]');
  await page.click(`.submission-item[data-id="${submission.id}"]`);
  await page.waitForSelector(".review-form");
  await page.selectOption('.review-form select[name="status"]', "observada");
  const [reviewed] = await Promise.all([
    page.waitForResponse((r) => r.url().endsWith(`/api/submissions/${submission.id}/review`)),
    page.click('.review-form button:has-text("Guardar correccion")'),
  ]);
  assert(reviewed.ok(), `la corrección debía guardarse: ${await reviewed.text()}`);

  step("docente del otro curso: sigue viendo a esa persona entre los estudiantes y en las notas");
  const { page: other } = await login(TEACHER, "docente");
  await coursesLoaded(other);
  await other.click('.tab[data-view="groups"]:visible');
  await other.locator(`#group-directory [data-group-open][data-group-id="${group.id}"]`).first().click();
  await other.locator("#group-workspace").getByText(PERSON_NAME).first().waitFor();
  await other.click('.tab[data-view="gradebook"]:visible');
  await other.selectOption("#gradebook-course-filter", taken.id);
  await other.locator(`#teacher-gradebook tr[data-student-id="${person.id}"]`).waitFor();
  await apiPost(other, "/api/grades/scores", { component_id: item.id, student_id: person.id, raw_points: 7.5 });
  const { courses } = await readJson(other, "/api/academic/context");
  assert(courses.find((c) => c.id === taken.id).members.some((m) => m.id === person.id), "debía seguir entre los inscriptos");
  assert(!courses.find((c) => c.id === TAUGHT).members.some((m) => m.id === person.id), "no debía figurar como inscripta donde enseña");
});
