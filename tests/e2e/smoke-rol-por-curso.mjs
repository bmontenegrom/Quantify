import { ADMIN, TEACHER, apiPost, askedFrom, assert, coursesLoaded, holdList, holdRoute, revealFolds, step, withE2E } from "./lib.mjs";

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
  const listed = async (tab, courseId) => {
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

  step("ambos roles: lo que llega tarde se dibuja en la pantalla abierta, sin perder lo escrito");
  const TEACH_CONTEXT = { url: /\/api\/academic\/context$/, side: "teach" };
  const TAKE_CONTEXT = { url: /\/api\/academic\/context$/, side: "take" };
  const dialogs = [];
  page.on("dialog", (dialog) => dialogs.push(dialog.message()));
  const visit = async (tab, view) => {
    await page.click(`.tab:text-is("${tab}")`);
    await page.waitForFunction(
      ([name, id]) => document.querySelector(`#${id}-view.active`) && document.querySelector(".tab.active")?.textContent === name,
      [tab, view],
    );
  };
  const late = await holdList(page, TEACH_CONTEXT);
  await visit("Mis entregas", "submissions");
  await apiPost(admin, "/api/practices", { name: "Llega tarde", analysis_kind: "estadistico" });
  await visit("Prácticas", "practices");
  await late.arrived;
  await page.click("#practice-catalog summary:text-is('Nueva práctica')");
  await page.fill('#new-practice-form [name="name"]', "A medio escribir");
  assert((await page.locator('[data-practice-open][data-practice-id="llega-tarde"]').count()) === 0, "la práctica nueva todavía no debía estar");
  await late.release();
  await page.waitForSelector('[data-practice-id="llega-tarde"]', { state: "attached" });
  assert((await page.inputValue('#new-practice-form [name="name"]')) === "A medio escribir", "no debía perderse el nombre escrito");
  assert(await page.isVisible("#new-practice-form"), "el panel debía seguir abierto");
  assert(await page.evaluate(() => document.activeElement?.closest("#new-practice-form") !== null), "el foco debía seguir en el formulario");
  await page.unroute(TEACH_CONTEXT.url);

  await visit("Mis entregas", "submissions");
  const lateAgain = await holdList(page, TEACH_CONTEXT);
  const catalogLoaded = () => page.waitForResponse((r) => new URL(r.url()).pathname === "/api/instruments");
  await Promise.all([catalogLoaded(), visit("Instrumentos", "instruments")]);
  await lateAgain.arrived;
  await page.fill('#new-instrument-form [name="name"]', "Tester a medio cargar");
  const [catalog] = await Promise.all([catalogLoaded(), lateAgain.release()]);
  await catalog.finished();
  await page.evaluate(() => new Promise((done) => setTimeout(done, 100)));
  assert((await page.inputValue('#new-instrument-form [name="name"]')) === "Tester a medio cargar", "no debía perderse el instrumento escrito");
  await page.unroute(TEACH_CONTEXT.url);

  step("ambos roles: cambiar de lado no pregunta y conserva el formulario de la práctica");
  await visit("Prácticas", "practices");
  await page.click('[data-practice-open][data-practice-id="llega-tarde"]');
  await page.locator("#practice-info-form").waitFor({ state: "attached" });
  await revealFolds(page, "#practice-info-form");
  await page.fill('#practice-info-form [name="description"]', "Texto sin guardar");
  await visit("Datos", "account");
  await visit("Prácticas", "practices");
  assert((await page.inputValue('#practice-info-form [name="description"]')) === "Texto sin guardar", "debía conservar el texto");
  assert(dialogs.length === 0, `no debía preguntar nada, preguntó ${dialogs}`);

  step("ambos roles: la nota borrada avisa bien aunque ya esté del otro lado");
  const exams = await apiPost(admin, "/api/grades/categories", { course_id: TAUGHT, kind: "parcial", name: "Pruebas", equal_items: true, total_points: 10 });
  await apiPost(admin, "/api/grades/components", { category_id: exams.id, name: "Prueba corta", max_points: 10 });
  await visit("Cargar notas", "gradebook");
  const input = page.locator("#teacher-gradebook .grade-input").first();
  await input.waitFor();
  const cell = await input.evaluate((el) => ({ component_id: el.dataset.componentId, student_id: el.dataset.studentId }));
  await input.fill("1");
  await Promise.all([page.waitForResponse((r) => r.url().endsWith("/api/grades") && askedFrom("teach")(r.request())), input.press("Tab")]);
  const GRADES = /\/api\/grades$/;
  await page.route(GRADES, async (route) => {
    if (!askedFrom("teach")(route.request())) return route.fallback();
    const response = await route.fetch();
    const books = await response.json();
    for (const student of books.flatMap((book) => book.students)) {
      if (student.student.id === cell.student_id) student.scores.unshift({ component_id: cell.component_id, source: "informe" });
    }
    await route.fulfill({ response, json: books });
  });
  const saving = await holdRoute(page, "**/api/grades/scores");
  await input.fill("");
  await input.press("Tab");
  await saving.arrived;
  await visit("Mis entregas", "submissions");
  await saving.release();
  await page.getByText("Se restauró la nota del informe").and(page.locator(":visible")).first().waitFor({ timeout: 10_000 });
  await page.unroute(GRADES);
  await page.unroute("**/api/grades/scores");

  step("ambos roles: las prácticas que cursa aparecen aunque el pedido tarde o falle");
  const nav = `#practice-nav-children [data-practice-id="${PRACTICE}"]`;
  const slow = await holdList(page, TAKE_CONTEXT);
  await page.reload();
  await slow.arrived;
  await page.waitForSelector("#app-shell:not(.hidden)");
  await visit("Mis entregas", "submissions");
  await visit("Entregas", "submissions");
  assert((await page.locator(nav).count()) === 0, "las prácticas todavía no debían estar");
  slow.open();
  await page.waitForSelector(nav, { state: "attached" });
  await page.unroute(TAKE_CONTEXT.url);

  let failures = 0;
  let broken = true;
  await page.route(TAKE_CONTEXT.url, (route) => {
    if (!askedFrom("take")(route.request())) return route.fallback();
    if (!broken) return route.continue();
    failures += 1;
    return route.fulfill({ status: 409, contentType: "application/json", body: JSON.stringify({ error: "No se pudo cargar" }) });
  });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await visit("Mis entregas", "submissions");
  await page.waitForFunction(() => document.body.textContent.includes("No se pudo cargar"));
  await page.waitForLoadState("networkidle");
  assert(failures >= 2, `debían fallar el pedido inicial y el del cambio de lado, fallaron ${failures}`);
  broken = false;
  await visit("Entregas", "submissions");
  await page.waitForSelector(nav, { state: "attached" });
  await page.unroute(TAKE_CONTEXT.url);

  step("ambos roles: la recarga de fondo no borra nada escrito, elegido ni marcado en ninguna pantalla");
  await apiPost(admin, `/api/academic/institutes/${institute}/staff`, { user_id: person.id, manager: true });
  for (const n of [1, 2, 3, 4]) {
    const extra = await apiPost(admin, "/api/users", { email: `docente${n}@quantify.local`, password: PERSON.password, display_name: `Docente ${n}`, role: "docente" });
    if (n > 2) await apiPost(admin, `/api/academic/institutes/${institute}/staff`, { user_id: extra.id });
  }
  for (const n of [1, 2]) {
    const extra = await apiPost(admin, "/api/users", { email: `alumno${n}@quantify.local`, password: PERSON.password, display_name: `Alumno ${n}`, role: "estudiante" });
    await apiPost(admin, `/api/academic/courses/${TAUGHT}/members`, { user_id: extra.id });
  }
  for (const n of [1, 2]) {
    await apiPost(admin, `/api/academic/courses/${TAUGHT}/groups`, { name: `Grupo extra ${n}`, subgroup_count: 4 });
    const { id } = await apiPost(admin, "/api/practices", { name: `Para habilitar ${n}`, analysis_kind: "estadistico" });
    await apiPost(admin, `/api/practices/${id}/quantities`, { symbol: "x", name: "Largo", unit: "m", repeated: true, quantity: "longitud" });
    await apiPost(admin, `/api/practices/${id}/results`, { symbol: "y", name: "Doble", unit: "m", formula: "2*x", is_final: true });
    await apiPost(admin, `/api/practices/${id}/status`, { status: "publicada" });
  }
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.waitForSelector(DRAWN.submissions[0]);
  page.setDefaultTimeout(10_000);
  const fieldsOf = (view) =>
    page.locator(`#${view}-view`).evaluate((root) => ({
      open: [...root.querySelectorAll("details[open] > summary")].map((el) => el.textContent.trim()),
      focus: document.activeElement?.name || JSON.stringify({ ...document.activeElement?.dataset }),
      fields: [...root.querySelectorAll("input, select, textarea")].map((el) =>
        [el.form?.getAttribute("id"), el.name || JSON.stringify({ ...el.dataset }), el.value, el.checked, el.files?.length, el.validity.badInput, el.disabled, el.closest("[hidden]") !== null, [...(el.selectedOptions ?? [])].map((o) => o.value).join("+")].join("|"),
      ),
    }));
  const survives = async (tab, view, redrawn, type, { from = "Mis entregas", fromView = "submissions", list = TEACH_CONTEXT } = {}) => {
    await visit(from, fromView);
    await page.waitForLoadState("networkidle");
    const held = await holdList(page, list);
    await visit(tab, view);
    await held.arrived;
    await type();
    const before = await fieldsOf(view);
    if (redrawn) await page.locator(redrawn).first().evaluate((el) => (el.dataset.old = "1"));
    await held.release();
    if (redrawn) await page.waitForFunction((selector) => document.querySelector(selector) && !document.querySelector(selector).dataset.old, redrawn);
    await page.waitForLoadState("networkidle");
    await page.evaluate(() => new Promise((done) => setTimeout(done, 100)));
    const after = await fieldsOf(view);
    for (const key of ["open", "focus"]) assert(JSON.stringify(after[key]) === JSON.stringify(before[key]), `${tab}: cambió ${key}: ${JSON.stringify(before[key])} → ${JSON.stringify(after[key])}`);
    const lost = before.fields.filter((field, i) => field !== after.fields[i]);
    assert(!lost.length && before.fields.length === after.fields.length, `${tab}: se perdió ${lost}, quedó ${after.fields.filter((field, i) => field !== before.fields[i])}`);
    await page.unroute(list.url);
  };
  const file = (name) => ({ name, mimeType: "application/octet-stream", buffer: Buffer.from("contenido") });
  const last = async (selector) => {
    await revealFolds(page, selector);
    const values = await page.locator(`${selector} option`).evaluateAll((options) => options.map((o) => o.value));
    assert(values.length > 1, `${selector} debía tener varias opciones, vi ${values}`);
    await page.selectOption(selector, values.at(-1));
  };
  const openCourse = async () => {
    await page.click(`[data-course-open][data-course-id="${TAUGHT}"]`);
    await page.locator("#course-group-form").waitFor({ state: "attached" });
  };

  await survives("Cursos", "courses", "#institute-panel h3", async () => {
    await last("[data-institute-add] select");
    await page.click("#course-create-panel summary").catch(() => {});
    await page.locator('#course-create-form [name="name"]').evaluate((el) => (el.value = "Curso a medio crear"));
    await page.focus("[data-institute-add] select");
  });
  await survives("Cursos", "courses", "#course-workspace h3", async () => {
    await openCourse();
    await revealFolds(page, "#course-group-form");
    await page.fill('#course-group-form [name="subgroup_count"]', "7");
    await page.selectOption('#course-group-form [name="weekday"]', "3");
    await page.fill('#course-group-form [name="start_time"]', "10:30");
    await last('#course-staff-form [name="user_id"]');
    await page.check('#course-staff-form [name="manager"]');
    await last('#course-practice-form [name="practice_id"]');
    await page.fill('#course-profile-form [name="name"]', "Nombre a medio cambiar");
    await revealFolds(page, "#course-import-form");
    await page.setInputFiles('#course-import-form [name="file"]', file("inscriptos.ods"));
    await revealFolds(page, "#course-group-form");
    await page.fill('#course-group-form [name="name"]', "Grupo a medio crear");
  });
  await survives("Cursos", "courses", "#course-workspace h3", async () => {
    await openCourse();
    await page.locator('#course-profile-form [name="submission_edit_hours"]').press("e");
    await page.locator("[data-practice-week]").first().focus();
    await page.keyboard.type("1");
    assert(await page.locator("[data-practice-week]").first().evaluate((el) => el.validity.badInput), "la fecha debía quedar a medio escribir");
  });
  await survives("Cursos", "courses", "#course-workspace h3", async () => {
    await openCourse();
    await page.locator("[data-references-toggle]").first().click();
    await page.locator('[data-ref-row] [name="value"]').first().fill("9.8");
  });
  const taughtGroup = await page.evaluate(async (id) => (await (await fetch("/api/academic/context")).json()).courses.find((c) => c.id === id).groups.find((g) => g.members.length && g.name !== "General").id, TAUGHT);
  await survives("Grupos", "groups", "#group-workspace h3", async () => {
    await page.click(`#group-directory [data-group-open][data-group-id="${taughtGroup}"]`);
    await page.fill('#group-subgroup-names-form [name="2"]', "Mesa dos");
    await page.locator("[data-board-select]").first().check();
    await page.selectOption("[data-board-add-select]", await page.locator("[data-board-add-select] option").evaluateAll((options) => options.slice(0, 2).map((o) => o.value)));
    await page.fill('#group-profile-form [name="name"]', "Grupo a medio cambiar");
  });
  await survives("Grupos", "groups", "#group-workspace h3", async () => {
    await page.click(`#group-directory [data-group-open][data-group-id="${taughtGroup}"]`);
    await page.locator('#group-profile-form [name="subgroup_count"]').press("e");
  });
  await survives("Estudiantes", "students", "#student-workspace h3", async () => {
    await page.click("#student-directory [data-student-open]");
    await last('#student-group-form [name="group_id"]');
  });
  await survives("Usuarios", "users", "#user-list tbody tr", async () => {
    await page.locator('#user-list [data-user-action="reset"]').first().evaluate((el) => el.click());
    await page.locator('[data-user-form="reset"] [name="password"]').evaluate((el) => (el.value = "clave a medio"));
    await page.locator('#user-form [name="email"]').evaluate((el) => (el.value = "a-medio@quantify.local"));
  });
  await survives("Asistencia", "attendance", "#attendance-grid > *", async () => {
    await page.waitForSelector(DRAWN.attendance[1]);
    await page.check("#attendance-missed-any");
    await last("#attendance-group");
  });
  await survives("Entregas", "submissions", null, async () => {
    await page.click(DRAWN.submissions[0]);
    await page.waitForSelector(".review-form");
    await page.selectOption('.review-form select[name="status"]', "aprobada");
    await page.locator(".review-form textarea").first().fill("Comentario a medio escribir");
  });
  const draft = "/api/practices/llega-tarde";
  const part = await apiPost(admin, `${draft}/parts`, { title: "Parte medida", analysis_kind: "estadistico" });
  const section = await apiPost(admin, `${draft}/sections`, { title: "Primera sección", part_id: part.id });
  await apiPost(admin, `${draft}/quantities`, { symbol: "w", name: "Ancho", unit: "m", repeated: true, quantity: "longitud", section_id: section.id });
  await survives("Prácticas", "practices", "#practice-workspace h3", async () => {
    await page.click('[data-practice-open][data-practice-id="llega-tarde"]');
    await page.locator("#practice-file-form").waitFor({ state: "attached" });
    await revealFolds(page, "#practice-file-form");
    await page.setInputFiles('#practice-file-form [name="file"]', file("guia.pdf"));
    await revealFolds(page, '[data-expansion-form] [name="mode"]');
    await page.locator('[data-expansion-form] [name="mode"]').first().selectOption("t");
    await revealFolds(page, '#new-result-form [name="section_id"]');
    await page.selectOption('#new-result-form [name="section_id"]', section.id);
    await page.selectOption('#new-result-form [name="compare_with"]', "w");
    await last('#new-result-form [name="tails"]');
    await revealFolds(page, "#practice-info-form");
    await page.fill('#practice-info-form [name="description"]', "Descripción a medio escribir");
  });
  await survives("Instrumentos", "instruments", "#instrument-workspace h3", async () => {
    await page.click("[data-instrument-open]");
    await page.fill('#instrument-profile-form [name="name"]', "Instrumento a medio cambiar");
    await page.selectOption('#new-scale-form [name="b_model"]', "fabricante");
    await page.fill('#new-scale-form [name="spec_fixed"]', "0.5");
    await page.locator('#new-scale-form [name="step"]').press("e");
  });
  await survives("Datos", "account", null, async () => {
    await page.fill("#account-display-name", "Nombre a medio cambiar");
    await last("#account-default-group");
  }, { from: "Entregas", list: TAKE_CONTEXT });

  await survives("Cargar notas", "gradebook", "#grade-schema h3", async () => {
    await page.waitForSelector("#teacher-gradebook .grade-input");
    await revealFolds(page, '#grade-category-form [name="name"]');
    await page.fill('#grade-category-form [name="name"]', "Categoría a medio crear");
    await page.locator("#teacher-gradebook .grade-input").first().focus();
    await page.keyboard.type("3");
  });
  await survives("Cargar notas", "gradebook", null, async () => {
    await page.waitForSelector("#teacher-gradebook .grade-input");
    await page.locator('#grade-category-form [name="min_pct"]').press("e");
  });

  await survives("Cargar notas", "gradebook", null, async () => {
    await page.locator("#teacher-gradebook .grade-input").first().focus();
    await page.keyboard.type("4");
  }, { list: { url: /\/api\/grades$/, side: "teach" } });

  step("ambos roles: la grilla de notas se actualiza al entrar aunque se esté guardando una nota");
  await visit("Estudiantes", "students");
  await page.locator(`#student-directory tr:has-text("Alumno 1") [data-student-open]`).click();
  const studentGrade = page.locator("#student-grades-panel .grade-input").first();
  await studentGrade.waitFor();
  await page.waitForLoadState("networkidle");
  const pendingGrade = await holdRoute(page, "**/api/grades/scores");
  await studentGrade.fill("6");
  await studentGrade.press("Tab");
  await pendingGrade.arrived;
  await page.locator("#teacher-gradebook > *").first().evaluate((el) => (el.dataset.old = "1"));
  await visit("Cargar notas", "gradebook");
  await page.waitForSelector("#teacher-gradebook > :not([data-old]) .grade-input");
  await pendingGrade.release();
  await page.waitForFunction(() => [...document.querySelectorAll("#teacher-gradebook .grade-input")].some((el) => el.value === "6"));
  await page.unroute("**/api/grades/scores");

  step("ambos roles: la recarga de fondo no cambia el curso ni rehace el borrador que se está probando");
  const second = await apiPost(admin, "/api/academic/courses", { name: "Segundo curso que enseña", term: "2026", institute_id: institute });
  await apiPost(admin, `/api/academic/courses/${second.id}/staff`, { user_id: person.id, manager: true });
  await apiPost(admin, `/api/academic/courses/${second.id}/practices`, { practice_id: "para-habilitar-2" });
  await apiPost(admin, "/api/instruments", { course_id: second.id, name: "Regla del segundo curso", kind: "analogico", quantity: "longitud", unit: "m" });
  await page.reload();
  await page.waitForSelector(DRAWN.submissions[0]);
  await page.waitForLoadState("networkidle");
  await visit("Mis entregas", "submissions");
  await page.waitForLoadState("networkidle");
  const lateDraft = await holdList(page, TEACH_CONTEXT);
  await visit("Prácticas", "practices");
  await lateDraft.arrived;
  await page.click('[data-practice-open][data-practice-id="para-habilitar-2"]');
  await page.click("[data-practice-try-draft]");
  const reading = page.locator("#measurement-fields input[type=number], #measurement-fields input[type=text]").first();
  await reading.fill("1.5");
  const draftCourse = () => page.evaluate(() => [document.querySelector("#course-select").value, document.querySelector("#course-select").options[0].value]);
  const [chosenCourse, firstCourse] = await draftCourse();
  assert(chosenCourse === second.id && firstCourse !== second.id, `el borrador debía abrirse en el segundo curso, vi ${chosenCourse}`);
  await reading.evaluate((el) => (el.dataset.old = "1"));
  await lateDraft.release();
  await page.waitForLoadState("networkidle");
  await page.evaluate(() => new Promise((done) => setTimeout(done, 100)));
  assert((await draftCourse())[0] === second.id, "no debía cambiar el curso del borrador");
  assert((await reading.getAttribute("data-old")) === "1" && (await reading.inputValue()) === "1.5", "no debía rehacer el formulario del borrador");
  await page.unroute(TEACH_CONTEXT.url);

  step("ambos roles: el error de un curso que ya no está elegido no borra los instrumentos");
  await visit("Prácticas", "practices");
  const failing = new RegExp(`/api/instruments\\?course_id=${TAUGHT}$`);
  await page.waitForLoadState("networkidle");
  const lateError = await holdRoute(page, failing, "Error del curso anterior");
  await visit("Instrumentos", "instruments");
  await lateError.arrived;
  await page.selectOption("#instrument-course-filter", second.id);
  const rule = page.locator("#instrument-catalog").getByText("Regla del segundo curso").first();
  await rule.waitFor();
  await lateError.release();
  await page.evaluate(() => new Promise((done) => setTimeout(done, 100)));
  assert(await rule.isVisible(), "debía seguir la lista del curso elegido");
  assert(!(await page.locator("#instruments-view").textContent()).includes("Error del curso anterior"), "no debía mostrar el error del otro curso");
  await page.unroute(failing);

  step("ambos roles: las listas que llegan después de cambiar de lado se guardan para la vuelta");
  for (const [list, tab, view, drawn] of [
    [{ url: /\/api\/submissions$/, side: "teach" }, "Entregas", "submissions", DRAWN.submissions[0]],
    [{ url: /\/api\/grades$/, side: "teach" }, "Cargar notas", "gradebook", "#teacher-gradebook .grade-input"],
  ]) {
    if (view === "gradebook") {
      await page.reload();
      await page.waitForLoadState("networkidle");
    }
    const first = await holdList(page, list);
    if (view === "gradebook") await visit(tab, view);
    else await page.reload();
    await first.arrived;
    await visit("Mis entregas", "submissions");
    await first.release();
    await page.unroute(list.url);
    const second = await holdList(page, list);
    await visit(tab, view);
    await second.arrived;
    await page.waitForSelector(drawn);
    await second.release();
    await page.unroute(list.url);
  }

  step("ambos roles: si falla la recarga de fondo, el instrumento abierto y lo escrito siguen");
  const INSTRUMENTS = /\/api\/instruments\?course_id=/;
  const settle = () => page.evaluate(() => new Promise((done) => setTimeout(done, 100)));
  await visit("Mis entregas", "submissions");
  await page.waitForLoadState("networkidle");
  const lateCourses = await holdList(page, TEACH_CONTEXT);
  await Promise.all([page.waitForResponse(INSTRUMENTS), visit("Instrumentos", "instruments")]);
  await lateCourses.arrived;
  await page.click("[data-instrument-open]");
  await page.fill('#new-scale-form [name="label"]', "Escala a medio escribir");
  await page.route(INSTRUMENTS, (route) => route.fulfill({ status: 409, contentType: "application/json", body: JSON.stringify({ error: "Falla de los instrumentos" }) }));
  await lateCourses.release();
  await page.waitForFunction(() => document.querySelector("#instruments-view").textContent.includes("Falla de los instrumentos"));
  assert((await page.locator("#new-scale-form").count()) === 1, "debía seguir abierto el instrumento");
  assert((await page.inputValue('#new-scale-form [name="label"]')) === "Escala a medio escribir", "no debía perderse la escala escrita");
  await page.unroute(INSTRUMENTS);
  await page.unroute(TEACH_CONTEXT.url);

  step("ambos roles: una lista de instrumentos vieja no pisa la que se pidió después de guardar");
  await visit("Prácticas", "practices");
  await page.waitForLoadState("networkidle");
  const oldList = { gate: Promise.withResolvers(), ready: Promise.withResolvers(), held: false };
  await page.route(INSTRUMENTS, async (route) => {
    if (oldList.held) return route.continue();
    oldList.held = true;
    const response = await route.fetch();
    oldList.ready.resolve();
    await oldList.gate.promise;
    await route.fulfill({ response });
  });
  await visit("Instrumentos", "instruments");
  await oldList.ready.promise;
  await page.evaluate(() => document.querySelector("#new-instrument-form").closest("details")?.setAttribute("open", ""));
  for (const [name, value] of Object.entries({ name: "Calibre recién creado", quantity: "longitud", unit: "m" })) await page.fill(`#new-instrument-form [name="${name}"]`, value);
  await page.click('#new-instrument-form button[type="submit"]');
  const created = page.locator("#instrument-catalog").getByText("Calibre recién creado").first();
  await created.waitFor();
  const oldAnswer = page.waitForResponse(INSTRUMENTS);
  oldList.gate.resolve();
  await (await oldAnswer).finished();
  await settle();
  assert((await created.count()) === 1, "el instrumento nuevo debía seguir en la lista");
  await page.unroute(INSTRUMENTS);

  const TEACH_GRADES = { url: /\/api\/grades$/, side: "teach" };
  const halfNumber = "#grade-schema [data-category-edit] [name=min_pct]";
  const newName = '#grade-category-form [name="name"]';
  const drawnCategory = (name) =>
    page.waitForFunction((wanted) => [...document.querySelectorAll("#grade-schema [data-category-edit] [name=name]")].some((el) => el.value === wanted), name);
  const gradeSaid = (text) => page.waitForFunction((wanted) => document.querySelector("#grade-status").textContent === wanted, text);
  const stillHalf = (selector) => page.locator(selector).first().evaluate((el) => el.validity.badInput);
  await visit("Cargar notas", "gradebook");
  await page.selectOption("#gradebook-course-filter", TAUGHT);
  for (const [when, name, back] of [
    ["del otro lado", "Creada desde el otro lado", false],
    ["ya de vuelta en «Cargar notas»", "Creada con la recarga lenta", true],
  ]) {
    step(`ambos roles: si la recarga de la categoría creada termina ${when}, se ve y sigue el número a medio escribir`);
    await revealFolds(page, halfNumber);
    await page.locator(halfNumber).first().press("-");
    await revealFolds(page, newName);
    await page.fill(newName, name);
    const creating = await holdRoute(page, "**/api/grades/categories");
    await page.click('#grade-category-form button[type="submit"]');
    await creating.arrived;
    await visit("Mis entregas", "submissions");
    let first;
    const reloading = await holdRoute(page, TEACH_GRADES.url, null, (request) => askedFrom(TEACH_GRADES.side)(request) && (first ??= request) === request);
    await creating.release();
    await page.unroute("**/api/grades/categories");
    await reloading.arrived;
    if (!back) {
      await reloading.release();
      await gradeSaid("Categoría creada");
    }
    await visit("Cargar notas", "gradebook");
    await drawnCategory(name);
    assert(await stillHalf(halfNumber), "el número a medio escribir debía seguir al volver");
    if (back) {
      await reloading.release();
      await gradeSaid("Categoría creada");
    }
    assert((await page.inputValue(newName)) === "", "el formulario enviado debía quedar vacío");
    assert(await stillHalf(halfNumber), "el número a medio escribir debía seguir");
    await page.unroute(TEACH_GRADES.url);
  }

  step("ambos roles: dos guardados del esquema que terminan del otro lado dejan vacíos los dos formularios");
  const newItem = "#grade-schema [data-item-create]";
  await revealFolds(page, `${newItem} [name="name"]`);
  await page.fill(newName, "Primera de dos");
  await page.locator(newItem).first().evaluate((form) => {
    for (const [name, value] of Object.entries({ name: "Segundo de dos", max_points: "10", weight_points: "5" })) if (form.elements[name]) form.elements[name].value = value;
  });
  const firstSave = await holdRoute(page, "**/api/grades/categories");
  const secondSave = await holdRoute(page, "**/api/grades/components");
  await page.click('#grade-category-form button[type="submit"]');
  await firstSave.arrived;
  await page.locator(`${newItem} button[type="submit"]`).first().click();
  await secondSave.arrived;
  await visit("Mis entregas", "submissions");
  await firstSave.release();
  await gradeSaid("Categoría creada");
  await secondSave.release();
  await gradeSaid("Ítem creado");
  await page.unroute("**/api/grades/categories");
  await page.unroute("**/api/grades/components");
  await visit("Cargar notas", "gradebook");
  await drawnCategory("Primera de dos");
  assert((await page.inputValue(newName)) === "", "la categoría enviada no debía volver al formulario");
  assert((await page.locator(`${newItem} [name="name"]`).first().inputValue()) === "", "el ítem enviado no debía volver al formulario");
  await page.locator(halfNumber).first().press("-");

  step("docente: bajar la libreta en PDF no borra el número a medio escribir");
  await Promise.all([page.waitForEvent("download"), page.click("#gradebook-export-pdf")]);
  assert(await stillHalf(halfNumber), "el número a medio escribir debía seguir después de bajar el PDF");

  step("ambos roles: el error de una acción de docente se ve aunque ya esté del otro lado");
  const inCourse = async () => {
    await visit("Cursos", "courses");
    await openCourse();
  };
  const submitIn = async (selector, fill = async () => {}) => {
    await revealFolds(page, `${selector} button[type="submit"]`);
    await fill();
    await page.click(`${selector} button[type="submit"]`);
  };
  const actions = [
    ["instituto", "**/api/academic/institutes/*/staff", async () => {
      await visit("Cursos", "courses");
      await submitIn("[data-institute-add]");
    }],
    ["curso nuevo", "**/api/academic/courses", async () => {
      await visit("Cursos", "courses");
      await submitIn("#course-create-form", async () => {
        await page.fill('#course-create-form [name="name"]', "No se crea");
        await page.fill('#course-create-form [name="term"]', "2026");
      });
    }],
    ["datos del curso", `**/api/academic/courses/${TAUGHT}`, async () => {
      await inCourse();
      await submitIn("#course-profile-form");
    }],
    ["personal", `**/api/academic/courses/${TAUGHT}/staff`, async () => {
      await inCourse();
      await submitIn("#course-staff-form");
    }],
    ["grupo", `**/api/academic/courses/${TAUGHT}/groups`, async () => {
      await inCourse();
      await submitIn("#course-group-form", () => page.fill('#course-group-form [name="name"]', "No se crea"));
    }],
    ["práctica", `**/api/academic/courses/${TAUGHT}/practices`, async () => {
      await inCourse();
      await submitIn("#course-practice-form");
    }],
    ["usuario", "**/api/users", async () => {
      await visit("Usuarios", "users");
      await submitIn("#user-form", async () => {
        await page.fill('#user-form [name="display_name"]', "No se crea");
        await page.fill('#user-form [name="email"]', "no-se-crea@quantify.local");
        await page.fill('#user-form [name="password"]', PERSON.password);
      });
    }],
    ["instrumento", "**/api/instruments", async () => {
      await visit("Instrumentos", "instruments");
      await submitIn("#new-instrument-form", async () => {
        for (const [name, value] of Object.entries({ name: "No se crea", quantity: "longitud", unit: "m" })) await page.fill(`#new-instrument-form [name="${name}"]`, value);
      });
    }],
    ["escala", "**/api/instruments/*/scales", async () => {
      await visit("Instrumentos", "instruments");
      await page.click("[data-instrument-open]");
      await submitIn("#new-scale-form", async () => {
        for (const [name, value] of Object.entries({ label: "No se crea", unit: "m", step: "1" })) await page.fill(`#new-scale-form [name="${name}"]`, value);
      });
    }],
    ["grupo existente", `**/api/academic/groups/${taughtGroup}`, async () => {
      await visit("Grupos", "groups");
      await page.click(`#group-directory [data-group-open][data-group-id="${taughtGroup}"]`);
      await submitIn("#group-profile-form");
    }],
    ["ficha", "**/api/academic/groups/*/members", async () => {
      await visit("Estudiantes", "students");
      await page.locator(`#student-directory tr:has-text("Alumno 1") [data-student-open]`).click();
      await submitIn("#student-group-form");
    }],
    ["esquema de notas", "**/api/grades/categories", async () => {
      await visit("Cargar notas", "gradebook");
      await submitIn("#grade-category-form", () => page.fill('#grade-category-form [name="name"]', "No se crea"));
    }],
    ["mover informe", "**/api/submissions/*/report", async () => {
      await visit("Entregas", "submissions");
      await page.click(DRAWN.submissions[0]);
      await page.selectOption(".move-subgroup-select", "1");
      await page.click(".move-report-btn");
    }],
    ["borrador", "**/api/practices/llega-tarde", async () => {
      await visit("Prácticas", "practices");
      await page.click('[data-practice-open][data-practice-id="llega-tarde"]');
      page.once("dialog", (dialog) => dialog.accept());
      await page.click("[data-practice-delete]");
    }],
  ];
  for (const [name, url, act] of actions) {
    const message = `Falla de ${name}`;
    await page.waitForLoadState("networkidle");
    const failing = await holdRoute(page, url, message);
    await act();
    await failing.arrived;
    await visit("Mis entregas", "submissions");
    await failing.release();
    await page.locator(".toast").getByText(message).waitFor().catch(() => assert(false, `no se vio el error de ${name}`));
    await page.unroute(url);
  }

  step("ambos roles: el error se ve aunque ya haya vuelto, si lo que mostraba el mensaje se cerró");
  const reopened = {
    "datos del curso": ["Cursos", "courses"],
    personal: ["Cursos", "courses"],
    grupo: ["Cursos", "courses"],
    práctica: ["Cursos", "courses"],
    instrumento: ["Instrumentos", "instruments"],
    escala: ["Instrumentos", "instruments"],
  };
  const clearToasts = () => page.evaluate(() => document.querySelectorAll(".toast").forEach((toast) => toast.remove()));
  for (const [name, url, act] of actions.filter(([name]) => reopened[name])) {
    const message = `Falla de ${name} al volver`;
    const failing = await holdRoute(page, url, message);
    await act();
    await failing.arrived;
    await visit("Mis entregas", "submissions");
    await visit(...reopened[name]);
    await failing.release();
    await page.locator(".toast").getByText(message).waitFor().catch(() => assert(false, `no se vio el error de ${name} al volver`));
    await page.unroute(url);
  }
  await clearToasts();
  const [, createUrl, createCourse] = actions.find(([name]) => name === "curso nuevo");
  const visibleError = await holdRoute(page, createUrl, "Falla a la vista");
  await createCourse();
  await visibleError.arrived;
  await visibleError.release();
  await page.locator("#admin-status").getByText("Falla a la vista").waitFor();
  assert((await page.locator(".toast").count()) === 0, "con el mensaje a la vista no debía repetirse en un aviso");
  await page.unroute(createUrl);

  step("ambos roles: si no se guardan los resultados finales, se avisa aunque ya no esté esa entrega a la vista");
  const RESULTS = "**/api/submissions/*/student-results";
  const openFirst = async (tab) => {
    await visit(tab, "submissions");
    await page.waitForFunction(() => import("/state.js").then(({ state }) => state.activeSubmissionId === null));
    await page.click(DRAWN.submissions[0]);
  };
  for (const [where, leave] of [
    ["del otro lado", () => visit("Entregas", "submissions")],
    ["con la entrega cerrada", () => page.click('.tab:text-is("Mis entregas")')],
  ]) {
    await openFirst("Mis entregas");
    await page.locator(".student-results-form .student-value").first().fill("9.5");
    const unsaved = await holdRoute(page, RESULTS, `Falla ${where}`);
    await page.click('.student-results-form button[type="submit"]');
    await unsaved.arrived;
    await leave();
    await page.waitForFunction(() => !document.querySelector(".student-results-form")?.checkVisibility());
    await unsaved.release();
    await page.locator(".toast").getByText(`No se guardaron los resultados: Falla ${where}`).waitFor().catch(() => assert(false, `no se avisó ${where}`));
    await page.unroute(RESULTS);
  }

  const holdAnswer = async (url, json = {}) => {
    const gate = Promise.withResolvers();
    const arrived = Promise.withResolvers();
    await page.route(url, async (route) => {
      arrived.resolve();
      await gate.promise;
      await route.fulfill({ json });
    });
    return { arrived: arrived.promise, release: gate.resolve };
  };
  const toastSays = (text, where) => page.locator(".toast").getByText(text).waitFor().catch(() => assert(false, `no se vio «${text}» ${where}`));

  step("ambos roles: guardar en una entrega que ya se dejó avisa y no vuelve a abrirla");
  const saveResults = async () => {
    await openFirst("Mis entregas");
    await page.locator(".student-results-form .student-value").first().fill("9.5");
    await page.click('.student-results-form button[type="submit"]');
  };
  const inReport = async () => {
    await openFirst("Entregas");
    await page.waitForSelector(".members-editor");
  };
  const closeOwn = () => page.click('.tab:text-is("Mis entregas")');
  for (const [url, act, leave, tab, done] of [
    [RESULTS, saveResults, closeOwn, "Mis entregas", "Resultados guardados"],
    [RESULTS, saveResults, () => visit("Notas", "grades"), "Notas", "Resultados guardados"],
    [RESULTS, saveResults, () => visit("Entregas", "submissions"), "Entregas", "Resultados guardados"],
    ["**/api/submissions/*/report", async () => {
      await inReport();
      await page.selectOption(".move-subgroup-select", "1");
      await page.click(".move-report-btn");
    }, () => visit("Cursos", "courses"), "Cursos", "Informe movido"],
    ["**/api/submissions/*/members", async () => {
      await inReport();
      await page.locator(".add-member-select").evaluate((select) => select.append(new Option("Otra persona", "otra", true, true)));
      await page.click(".add-member-btn");
    }, () => visit("Cursos", "courses"), "Cursos", "Integrante agregado al informe"],
    ["**/api/submissions/*/members/remove", async () => {
      await inReport();
      await page.locator(".remove-member-btn").first().click();
    }, () => visit("Cursos", "courses"), "Cursos", "Integrante quitado del informe"],
  ]) {
    await clearToasts();
    const slow = await holdAnswer(url);
    await act();
    await slow.arrived;
    await leave();
    await page.waitForFunction(() => ![...document.querySelectorAll(".student-results-form, .members-editor")].some((el) => el.checkVisibility()));
    slow.release();
    await toastSays(done, `en ${tab}`);
    assert((await activeTabs()).join() === tab, `debía seguir en ${tab}, vi ${await activeTabs()}`);
    await page.unroute(url);
  }

  step("ambos roles: si los resultados se guardaron y solo falla la recarga, no dice que no se guardaron");
  const RELOAD_FAILED = "Se guardó, pero no se pudieron actualizar los datos. Recargá la página.";
  await openFirst("Mis entregas");
  await page.waitForSelector(".student-results-form");
  const OWN_REPORT = /\/api\/submissions\/[^/]+$/;
  await clearToasts();
  await page.route(RESULTS, (route) => route.fulfill({ json: {} }));
  await page.route(OWN_REPORT, (route) => route.fulfill({ json: { entry_mode: "form", members: { length: 1 } } }));
  await page.click('.student-results-form button[type="submit"]');
  await toastSays(RELOAD_FAILED, "al fallar la recarga");
  assert((await page.locator('.toast:has-text("No se guardaron")').count()) === 0, "no debía decir que no se guardaron");
  await page.unroute(OWN_REPORT);

  step("ambos roles: si el cambio se guardó y la entrega no se puede volver a abrir, avisa que se guardó");
  const REMOVE_MEMBER = "**/api/submissions/*/members/remove";
  await page.route(REMOVE_MEMBER, (route) => route.fulfill({ json: {} }));
  const savedButNotOpened = async (open, act, done) => {
    await open();
    await clearToasts();
    await page.route(OWN_REPORT, (route) => route.fulfill({ status: 500, json: { error: "Falla al abrir" } }));
    await act();
    await page.locator("#submission-load-error").getByText("No se pudo abrir la entrega: Falla al abrir").waitFor();
    await toastSays(done, "al no poder abrir la entrega");
    await page.unroute(OWN_REPORT);
  };
  const openResults = async () => {
    await openFirst("Mis entregas");
    await page.waitForSelector(".student-results-form");
  };
  const submitResults = () => page.click('.student-results-form button[type="submit"]');
  await savedButNotOpened(openResults, submitResults, "Resultados guardados");
  await savedButNotOpened(inReport, () => page.locator(".remove-member-btn").first().click(), "Integrante quitado del informe");
  await page.unroute(REMOVE_MEMBER);

  step("ambos roles: si se va mientras se vuelve a abrir la entrega, igual avisa que se guardó");
  await openResults();
  await clearToasts();
  const slowOpen = await holdRoute(page, OWN_REPORT);
  await submitResults();
  await slowOpen.arrived;
  await visit("Notas", "grades");
  await slowOpen.release();
  await toastSays("Resultados guardados", "al irse durante la recarga");
  assert((await activeTabs()).join() === "Notas", `debía seguir en Notas, vi ${await activeTabs()}`);
  await page.unroute(OWN_REPORT);
  await page.unroute(RESULTS);

  step("docente: si la corrección se guardó y falla la recarga de la lista, el mensaje lo dice");
  const REVIEW = "**/api/submissions/*/review";
  const LIST = /\/api\/submissions$/;
  await openFirst("Entregas");
  await page.waitForSelector(".review-form");
  await clearToasts();
  const inReview = await page.evaluate(() => import("/state.js").then(({ state }) => state.activeSubmission));
  await page.route(REVIEW, (route) => route.fulfill({ json: inReview }));
  await page.route(LIST, (route) => route.fulfill({ status: 500, json: { error: "Falla al recargar" } }));
  await page.click('.review-form button[type="submit"]');
  await toastSays(RELOAD_FAILED, "al fallar la lista después de corregir");
  await page.unroute(REVIEW);
  await page.unroute(LIST);

  step("docente: si un cambio se guarda y solo falla la recarga, el mensaje dice que se guardó");
  await page.reload();
  await page.waitForSelector(DRAWN.submissions[0]);
  await page.waitForSelector(DRAWN.instruments[0], { state: "attached" });
  const accept = () => page.once("dialog", (dialog) => dialog.accept());
  const inInstrument = async () => {
    await visit("Instrumentos", "instruments");
    await page.locator("#instrument-catalog tr", { has: page.locator("[data-instrument-open]") }).filter({ hasNot: page.locator('td strong:text-is("0")') }).first().locator("[data-instrument-open]").click();
  };
  const failingReload = async (url, side) =>
    page.route(url, (route) => (askedFrom(side)(route.request()) ? route.fulfill({ status: 500, json: { error: "Falla al recargar" } }) : route.fallback()));
  const CONTEXT = [TEACH_CONTEXT.url, "teach", "#courses-view"];
  const CATALOG = [/\/api\/instruments\?course_id=/, "teach", "#instruments-view"];
  for (const [name, url, [reload, side, where], open, act] of [
    ["editar instrumento", /\/api\/instruments\/[^/?]+$/, CATALOG, inInstrument, () => page.click('#instrument-profile-form button[type="submit"]')],
    ["editar escala", /\/api\/instruments\/[^/]+\/scales\/[^/]+$/, CATALOG, inInstrument, async () => {
      await page.locator("[data-edit-scale]").first().click();
      await page.click('[data-edit-scale-form] button[type="submit"]');
    }],
    ["borrar escala", /\/api\/instruments\/[^/]+\/scales\/[^/]+$/, CATALOG, inInstrument, async () => {
      accept();
      await page.locator("[data-delete-scale]").first().click();
    }],
    ["borrar instrumento", /\/api\/instruments\/[^/?]+$/, CATALOG, () => visit("Instrumentos", "instruments"), async () => {
      accept();
      await page.locator("[data-instrument-delete]").first().click();
    }],
    ["instituto", "**/api/academic/institutes/*/staff", CONTEXT, () => visit("Cursos", "courses"), () => submitIn("[data-institute-add]")],
    ["personal", `**/api/academic/courses/${TAUGHT}/staff`, CONTEXT, inCourse, () => submitIn("#course-staff-form")],
    ["habilitar práctica", `**/api/academic/courses/${TAUGHT}/practices`, CONTEXT, inCourse, () => submitIn("#course-practice-form")],
    ["deshabilitar práctica", `**/api/academic/courses/${TAUGHT}/practices/remove`, CONTEXT, inCourse, async () => {
      accept();
      await page.locator("[data-disable-practice]").first().click();
    }],
    ["archivar", `**/api/academic/courses/${TAUGHT}`, CONTEXT, inCourse, async () => {
      accept();
      await page.click("#course-archive-toggle");
    }],
  ]) {
    await open();
    await page.route(url, (route) => (route.request().method() === "GET" ? route.fallback() : route.fulfill({ json: {} })));
    await failingReload(reload, side);
    await act();
    await page.waitForFunction(([view, text]) => [...document.querySelectorAll(`${view} .submission-meta`)].some((el) => el.textContent === text && el.checkVisibility()), [where, RELOAD_FAILED])
      .catch(() => assert(false, `${name}: no se vio que se guardó`));
    await page.unroute(url);
    await page.unroute(reload);
  }

  step("docente: si la categoría se creó y solo falla la recarga, el formulario enviado no vuelve lleno");
  await page.reload();
  await page.waitForSelector(DRAWN.submissions[0]);
  const createWithoutReload = async (name) => {
    await visit("Cargar notas", "gradebook");
    await revealFolds(page, newName);
    await page.fill(newName, name);
    await failingReload(TEACH_GRADES.url, "teach");
    await page.click('#grade-category-form button[type="submit"]');
    await gradeSaid(RELOAD_FAILED);
    await page.unroute(TEACH_GRADES.url);
  };
  const reenterGrades = async (name) => {
    await visit("Entregas", "submissions");
    await visit("Cargar notas", "gradebook");
    await drawnCategory(name);
  };
  await createWithoutReload("Creada sin recarga");
  await reenterGrades("Creada sin recarga");
  assert((await page.inputValue(newName)) === "", `la categoría enviada no debía volver, vi ${await page.inputValue(newName)}`);
  await createWithoutReload("Otra sin recarga");
  await page.fill(newName, "Escrita después");
  await reenterGrades("Otra sin recarga");
  assert((await page.inputValue(newName)) === "Escrita después", "no debía perderse lo escrito después de guardar");

  step("docente: guardar algo del curso no borra lo escrito en otro formulario ni devuelve el enviado");
  const groupName = '#course-group-form [name="name"]';
  const TOGGLED = "para-habilitar-1";
  const disableToggled = `[data-disable-practice][data-practice-id="${TOGGLED}"]`;
  const toggleOff = async () => {
    accept();
    await page.click(disableToggled);
    await page.waitForSelector(disableToggled, { state: "detached" });
  };
  await inCourse();
  await revealFolds(page, groupName);
  await page.fill(groupName, "Grupo a medio escribir");
  await page.selectOption('#course-practice-form [name="practice_id"]', TOGGLED);
  await page.click('#course-practice-form button[type="submit"]');
  await page.waitForSelector(disableToggled);
  assert((await page.inputValue(groupName)) === "Grupo a medio escribir", "habilitar una práctica no debía borrar el grupo escrito");
  assert((await page.inputValue('#course-practice-form [name="practice_id"]')) !== "", "debía quedar elegida otra práctica para habilitar");
  const GROUPS = `**/api/academic/courses/${TAUGHT}/groups`;
  const slowGroup = await holdAnswer(GROUPS, { id: "grupo-de-prueba" });
  await page.click('#course-group-form button[type="submit"]');
  await slowGroup.arrived;
  await toggleOff();
  slowGroup.release();
  await page.locator("[data-group-status]").getByText("Grupo creado").waitFor();
  await page.waitForLoadState("networkidle");
  assert((await page.inputValue(groupName)) === "", `el grupo enviado no debía volver al formulario, vi ${await page.inputValue(groupName)}`);
  await page.unroute(GROUPS);

  step("docente: una recarga vieja no pisa el tipo de análisis recién guardado");
  const { id: retyped } = await apiPost(admin, "/api/practices", { name: "Cambia de tipo", analysis_kind: "estadistico" });
  await page.reload();
  await page.waitForSelector(DRAWN.courses[0], { state: "attached" });
  await visit("Prácticas", "practices");
  await page.locator(`[data-practice-open][data-practice-id="${retyped}"]`).waitFor({ state: "attached" });
  await visit("Mis entregas", "submissions");
  await page.waitForLoadState("networkidle");
  const oldContext = { gate: Promise.withResolvers(), ready: Promise.withResolvers(), held: false };
  await page.route(TEACH_CONTEXT.url, async (route) => {
    if (oldContext.held || !askedFrom("teach")(route.request())) return route.fallback();
    oldContext.held = true;
    const response = await route.fetch();
    oldContext.ready.resolve();
    await oldContext.gate.promise;
    await route.fulfill({ response });
  });
  await visit("Prácticas", "practices");
  await oldContext.ready.promise;
  await page.click(`[data-practice-open][data-practice-id="${retyped}"]`);
  await page.locator("#practice-kind-form").waitFor({ state: "attached" });
  await revealFolds(page, "#practice-kind-form");
  await page.selectOption('#practice-kind-form [name="analysis_kind"]', "curva");
  const kindOf = () => page.evaluate((id) => import("/state.js").then(({ state }) => state.practices.find((p) => p.id === id).analysis_kind), retyped);
  const before = await kindOf();
  await page.click('#practice-kind-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelector("#practice-workspace").textContent.includes("Tipo de análisis guardado"));
  const saved = await kindOf();
  assert(saved !== before, `debía cambiar el tipo de análisis, sigue ${saved}`);
  oldContext.gate.resolve();
  await page.waitForLoadState("networkidle");
  await settle();
  assert((await kindOf()) === saved, `la recarga vieja no debía volver a ${before}`);
  await page.unroute(TEACH_CONTEXT.url);

  step("docente: si se va mientras da de baja, la ficha solo se cierra si la persona ya no está en sus cursos");
  await visit("Estudiantes", "students");
  await page.locator('#student-directory tr:has-text("Alumno 1") [data-student-open]').click();
  const opened = () => page.evaluate(() => import("/state.js").then(({ state }) => state.activeStudentId));
  const record = await opened();
  const REMOVED = `**/api/academic/courses/${TAUGHT}/members/remove`;
  const slowRemoval = await holdAnswer(REMOVED);
  accept();
  await page.click(`#student-workspace [data-unenroll][data-course-id="${TAUGHT}"]`);
  await slowRemoval.arrived;
  await visit("Mis entregas", "submissions");
  await page.waitForLoadState("networkidle");
  slowRemoval.release();
  await page.waitForResponse((response) => TEACH_CONTEXT.url.test(response.url()));
  await page.waitForLoadState("networkidle");
  await settle();
  assert((await opened()) === record, "la ficha debía seguir abierta: la persona sigue en el curso");
  await page.unroute(REMOVED);

  step("docente: si fallan los instrumentos de dos cursos seguidos, el formulario queda en el curso elegido");
  await page.reload();
  await page.waitForSelector(DRAWN.courses[0], { state: "attached" });
  await visit("Instrumentos", "instruments");
  await page.selectOption("#instrument-course-filter", TAUGHT);
  await page.waitForSelector("[data-instrument-open]");
  await page.waitForLoadState("networkidle");
  await page.route(INSTRUMENTS, (route) => route.fulfill({ status: 500, json: { error: "Falla de los instrumentos" } }));
  for (const course of [second.id, TAUGHT]) {
    await Promise.all([page.waitForResponse(INSTRUMENTS), page.selectOption("#instrument-course-filter", course)]);
    await settle();
    const target = await page.inputValue('#new-instrument-form [name="course_id"]');
    assert(target === course, `el instrumento debía crearse en ${course}, iba a ${target}`);
  }
  await page.unroute(INSTRUMENTS);

  step("ambos roles: el catálogo de prácticas que llega del otro lado se ve al volver aunque falle la recarga");
  await visit("Mis entregas", "submissions");
  await page.waitForLoadState("networkidle");
  const { id: parkedPractice } = await apiPost(admin, "/api/practices", { name: "Llega del otro lado", analysis_kind: "estadistico" });
  const parkedLoad = await holdList(page, TEACH_CONTEXT);
  await visit("Entregas", "submissions");
  await parkedLoad.arrived;
  await visit("Mis entregas", "submissions");
  await parkedLoad.release();
  await page.unroute(TEACH_CONTEXT.url);
  await settle();
  await failingReload(TEACH_CONTEXT.url, "teach");
  await visit("Prácticas", "practices");
  await page.waitForLoadState("networkidle");
  assert((await page.locator(`[data-practice-open][data-practice-id="${parkedPractice}"]`).count()) === 1, "debía verse la práctica nueva");
  await page.unroute(TEACH_CONTEXT.url);

  step("docente: si solo falla la recarga, los datos de la práctica, su borrado y la semana dicen que se guardó");
  await page.click(`[data-practice-open][data-practice-id="${parkedPractice}"]`);
  await page.locator("#practice-info-form").waitFor({ state: "attached" });
  await revealFolds(page, "#practice-info-form");
  await failingReload(TEACH_CONTEXT.url, "teach");
  await page.click('#practice-info-form button[type="submit"]');
  await page.locator(".practice-status").getByText(RELOAD_FAILED).waitFor().catch(() => assert(false, "los datos de la práctica debían decir que se guardaron"));
  await page.locator(".practice-status").evaluate((el) => el.remove());
  const STATUS = `**/api/practices/${parkedPractice}/status`;
  await page.route(STATUS, (route) => route.fulfill({ json: {} }));
  await page.click('#practice-workspace [data-practice-status="publicada"]');
  await page.locator(".practice-status").getByText(RELOAD_FAILED).waitFor().catch(() => assert(false, "publicar debía decir que se guardó"));
  await page.unroute(STATUS);
  await clearToasts();
  accept();
  await page.click("[data-practice-delete]");
  await toastSays(RELOAD_FAILED, "al borrar la práctica");
  assert(await page.locator("#practice-workspace").isHidden(), "la práctica borrada debía cerrarse");
  assert(await page.locator("#practice-catalog").isVisible(), "debía volver al catálogo");
  assert((await page.locator(`[data-practice-open][data-practice-id="${parkedPractice}"]`).count()) === 0, "la práctica borrada no debía seguir en el catálogo");
  await page.unroute(TEACH_CONTEXT.url);
  const { id: erased } = await apiPost(admin, "/api/practices", { name: "Se borra bien", analysis_kind: "estadistico" });
  await page.reload();
  await page.waitForSelector(DRAWN.courses[0], { state: "attached" });
  await visit("Prácticas", "practices");
  await page.click(`[data-practice-open][data-practice-id="${erased}"]`);
  accept();
  await page.click("[data-practice-delete]");
  await page.waitForSelector(`[data-practice-open][data-practice-id="${erased}"]`, { state: "detached" });
  await inCourse();
  const WEEK = `**/api/academic/courses/${TAUGHT}/practices/*/week`;
  await page.route(WEEK, (route) => route.fulfill({ json: {} }));
  await failingReload(TEACH_CONTEXT.url, "teach");
  await clearToasts();
  await page.locator("[data-practice-week]").first().fill("2026-08-03");
  await page.locator("[data-practice-week]").first().press("Enter");
  await toastSays(RELOAD_FAILED, "al guardar la semana");
  await page.unroute(WEEK);

  step("docente: lo que escribe en un curso mientras se crea otro no pasa al nuevo");
  const COURSES = "**/api/academic/courses";
  const createSlowly = async (hold) => {
    await visit("Entregas", "submissions");
    await visit("Cursos", "courses");
    if (await page.locator("#course-workspace-back").isVisible()) await page.click("#course-workspace-back");
    const creating = await hold();
    await submitIn("#course-create-form", async () => {
      await page.fill('#course-create-form [name="name"]', "Curso lento");
      await page.fill('#course-create-form [name="term"]', "2026");
    });
    await creating.arrived;
    await openCourse();
    await page.fill('#course-profile-form [name="name"]', "Texto del otro curso");
    await creating.release();
  };
  await createSlowly(() => holdAnswer(COURSES, { id: "sin-recarga" }));
  await page.locator("#admin-status").getByText("Curso creado, pero no se pudo actualizar la lista").waitFor();
  assert(await page.locator("#course-catalog").isVisible(), "si falla la recarga debía quedar el listado");
  await page.unroute(COURSES);
  await page.unroute(TEACH_CONTEXT.url);
  await visit("Entregas", "submissions");
  await visit("Cursos", "courses");
  await failingReload(TEACH_CONTEXT.url, "teach");
  await page.route(COURSES, (route) => route.fulfill({ json: { id: "sin-recarga" } }));
  await page.locator("#admin-status").evaluate((el) => (el.textContent = ""));
  await submitIn("#course-create-form", async () => {
    await page.fill('#course-create-form [name="name"]', "Curso sin recarga");
    await page.fill('#course-create-form [name="term"]', "2026");
  });
  await page.locator("#admin-status").getByText("Curso creado, pero no se pudo actualizar la lista").waitFor();
  assert(await page.locator("#institute-panel").isVisible(), "si falla la recarga debía seguir el panel de institutos");
  await page.unroute(COURSES);
  await page.unroute(TEACH_CONTEXT.url);
  await createSlowly(() => holdRoute(page, COURSES));
  await page.locator('#course-workspace h3:text-is("Curso lento")').waitFor();
  const profileName = await page.inputValue('#course-profile-form [name="name"]');
  assert(profileName === "Curso lento", `el curso nuevo no debía recibir lo escrito en el otro, vi ${profileName}`);
  await page.unroute(COURSES);

  step("docente: si el servidor rechaza un cambio, no se pierde nada de lo escrito y el error se ve");
  const lost = [];
  const rejects = async (name, url, act, kept) => {
    await clearToasts();
    const message = `Rechazo de ${name}`;
    await page.route(url, (route) => (route.request().method() === "GET" ? route.fallback() : route.fulfill({ status: 409, json: { error: message } })));
    await act();
    await page.waitForFunction((text) => [...document.querySelectorAll("main .submission-meta, .toast span")].some((el) => el.textContent === text && el.checkVisibility()), message)
      .catch(() => assert(false, `${name}: no se vio el error`));
    await settle();
    for (const [selector, value] of Object.entries(kept)) {
      const now = await page.inputValue(selector);
      if (now !== value) lost.push(`${name}: ${selector} quedó en «${now}»`);
    }
    await page.unroute(url);
  };
  const fillAll = async (fields) => {
    for (const [selector, value] of Object.entries(fields)) {
      await revealFolds(page, selector);
      if (await page.locator(selector).evaluate((el) => el.tagName === "SELECT")) await page.selectOption(selector, value);
      else await page.fill(selector, value);
    }
  };
  const lastOption = async (selector) => {
    const values = await page.locator(`${selector} option`).evaluateAll((options) => options.map((option) => option.value));
    assert(values.length > 1, `${selector} debía tener varias opciones`);
    return values.at(-1);
  };
  const send = (form) => page.click(`${form} button[type="submit"]`);
  await page.reload();
  await page.waitForSelector(DRAWN.courses[0], { state: "attached" });
  await inCourse();
  const practiceChoice = '#course-practice-form [name="practice_id"]';
  const staffChoice = '#course-staff-form [name="user_id"]';
  const copyName = '#course-duplicate-form [name="name"]';
  const written = {
    [groupName]: "Grupo rechazado",
    '#course-group-form [name="subgroup_count"]': "7",
    [practiceChoice]: await lastOption(practiceChoice),
    [staffChoice]: await lastOption(staffChoice),
    [copyName]: "Copia rechazada",
  };
  await fillAll(written);
  const COURSE = `**/api/academic/courses/${TAUGHT}`;
  await rejects("habilitar práctica", `${COURSE}/practices`, () => send("#course-practice-form"), written);
  await fillAll(written);
  await rejects("deshabilitar práctica", `${COURSE}/practices/remove`, async () => {
    accept();
    await page.locator("[data-disable-practice]").first().click();
  }, written);
  await fillAll(written);
  await rejects("agregar docente", `${COURSE}/staff`, () => send("#course-staff-form"), written);
  await fillAll(written);
  await rejects("crear grupo", `${COURSE}/groups`, () => send("#course-group-form"), written);
  await fillAll(written);
  await rejects("archivar", COURSE, async () => {
    accept();
    await page.click("#course-archive-toggle");
  }, written);
  await fillAll(written);
  await rejects("semana", WEEK, async () => {
    await page.locator("[data-practice-week]").first().fill("2026-08-10");
    await page.locator("[data-practice-week]").first().press("Enter");
  }, written);
  await fillAll(written);
  await rejects("duplicar", `${COURSE}/duplicate`, () => send("#course-duplicate-form"), written);
  assert(await page.isEnabled('#course-duplicate-form button[type="submit"]'), "debía poder volver a duplicar");
  await fillAll(written);
  await page.route(`${COURSE}/groups`, (route) => route.abort());
  await clearToasts();
  await send("#course-group-form");
  await page.locator("[data-group-status]").waitFor();
  if ((await page.inputValue(groupName)) !== written[groupName]) lost.push("sin conexión: se perdió el grupo");
  await page.unroute(`${COURSE}/groups`);
  await page.route(`${COURSE}/groups`, (route) => route.fulfill({ json: { id: "grupo-de-prueba" } }));
  await send("#course-group-form");
  await page.locator("[data-group-status]").getByText("Grupo creado").waitFor();
  await page.waitForLoadState("networkidle");
  assert((await page.inputValue(groupName)) === "", "al guardarse, el formulario del grupo debía quedar vacío");
  assert((await page.inputValue(copyName)) === written[copyName], "guardar el grupo no debía borrar el otro formulario");
  await page.unroute(`${COURSE}/groups`);
  assert(!lost.length, `se perdió lo escrito en el curso: ${lost.join("; ")}`);

  const inInstitutes = async () => {
    await admin.reload();
    await admin.waitForSelector("#app-shell:not(.hidden)");
    await admin.click('.tab[data-view="courses"]:visible');
    await admin.waitForSelector("#institute-create-form");
    await admin.waitForLoadState("networkidle");
  };
  await inInstitutes();
  const newInstitute = '#institute-create-form [name="name"]';
  const rename = '[data-institute-rename] [name="name"]';
  await revealFolds(admin, rename);
  await admin.locator(rename).first().fill("Nombre a medio cambiar");
  await admin.fill(newInstitute, "Instituto rechazado");
  const INSTITUTES = "**/api/academic/institutes";
  await admin.route(INSTITUTES, (route) => route.fulfill({ status: 409, json: { error: "Instituto repetido" } }));
  await admin.click('#institute-create-form button[type="submit"]');
  await admin.locator("#institute-status").getByText("Instituto repetido").waitFor();
  assert((await admin.inputValue(newInstitute)) === "Instituto rechazado", "no debía perderse el instituto rechazado");
  assert((await admin.locator(rename).first().inputValue()) === "Nombre a medio cambiar", "no debía perderse el otro nombre escrito");
  await admin.unroute(INSTITUTES);
  await admin.route(INSTITUTES, (route) => route.fulfill({ json: {} }));
  await admin.click('#institute-create-form button[type="submit"]');
  await admin.waitForFunction((selector) => document.querySelector(selector).value === "", newInstitute, { timeout: 10_000 });
  await admin.unroute(INSTITUTES);

  step("docente: si el servidor rechaza un instrumento o una escala, lo escrito sigue");
  await visit("Instrumentos", "instruments");
  await page.selectOption("#instrument-course-filter", TAUGHT);
  await inInstrument();
  const scaleName = '#new-scale-form [name="label"]';
  const instrumentName = '#instrument-profile-form [name="name"]';
  const editedScale = '[data-edit-scale-form] [name="label"]';
  await page.locator("[data-edit-scale]").first().click();
  const instrument = {
    [scaleName]: "Escala rechazada",
    '#new-scale-form [name="unit"]': "m",
    '#new-scale-form [name="b_model"]': "fabricante",
    '#new-scale-form [name="step"]': "0.5",
    '#new-scale-form [name="spec_fixed"]': "2",
    [instrumentName]: "Instrumento rechazado",
    [editedScale]: "Escala cambiada",
  };
  const ONE = /\/api\/instruments\/[^/?]+$/;
  const SCALES = /\/api\/instruments\/[^/]+\/scales$/;
  const ONE_SCALE = /\/api\/instruments\/[^/]+\/scales\/[^/]+$/;
  await fillAll(instrument);
  await rejects("instrumento", ONE, () => send("#instrument-profile-form"), instrument);
  assert((await page.locator("#instrument-workspace h3").first().textContent()) !== instrument[instrumentName], "el nombre rechazado no debía aparecer como guardado");
  await fillAll(instrument);
  await rejects("escala nueva", SCALES, () => send("#new-scale-form"), instrument);
  assert(await page.isVisible('#new-scale-form [name="spec_fixed"]'), "debían seguir a la vista los datos del fabricante");
  await fillAll(instrument);
  await rejects("escala", ONE_SCALE, () => send("[data-edit-scale-form]"), instrument);
  await fillAll(instrument);
  await rejects("borrar escala", ONE_SCALE, async () => {
    accept();
    await page.locator("[data-delete-scale]").first().click();
  }, instrument);
  assert(!lost.length, `se perdió lo escrito en el instrumento: ${lost.join("; ")}`);
  await page.route(SCALES, (route) => route.fulfill({ json: {} }));
  await failingReload(INSTRUMENTS, "teach");
  await send("#new-scale-form");
  await page.locator("#instrument-workspace").getByText("Escala agregada, pero no se pudo actualizar la lista").first().waitFor();
  assert((await page.inputValue(scaleName)) === "", "la escala guardada no debía volver al formulario");
  assert((await page.inputValue(instrumentName)) === instrument[instrumentName], "guardar la escala no debía borrar el nombre escrito");
  await page.unroute(INSTRUMENTS);
  await fillAll({ [scaleName]: "Escala guardada", '#new-scale-form [name="unit"]': "m", '#new-scale-form [name="step"]': "0.5" });
  await send("#new-scale-form");
  await page.locator("#instrument-workspace").getByText("Escala agregada", { exact: true }).first().waitFor();
  assert((await page.inputValue(scaleName)) === "", "al guardarse, el formulario de la escala debía quedar vacío");
  await page.unroute(SCALES);

  step("docente: la recarga de fondo no mueve la página al campo donde estaba escribiendo");
  await inCourse();
  await page.waitForLoadState("networkidle");
  await revealFolds(page, groupName);
  await page.fill(groupName, "Sin saltos");
  const topOf = () => page.locator("#course-group-form").evaluate((el) => Math.round(el.getBoundingClientRect().top));
  await page.locator("#course-group-form").evaluate((el) => {
    document.body.style.paddingBottom = "3000px";
    window.scrollBy(0, el.getBoundingClientRect().bottom + 200);
  });
  const above = await topOf();
  assert(above < 0, `el campo debía quedar fuera de la vista, está en ${above}`);
  await page.locator(groupName).evaluate((el) => (el.dataset.old = "1"));
  await page.evaluate(async () => (await import("/academic.js")).loadAcademic("teach", { typed: true }));
  await settle();
  assert((await page.locator(groupName).getAttribute("data-old")) === null, "debía redibujarse el formulario");
  assert(await page.locator(groupName).evaluate((el) => el === document.activeElement), "el foco debía seguir en el campo");
  assert((await topOf()) === above, `la página no debía moverse: ${above} → ${await topOf()}`);
  await page.evaluate(() => (document.body.style.paddingBottom = ""));

  step("docente: la corrección sin guardar sigue después de guardar otra cosa de la misma entrega");
  const COMMENT = '.review-form [name="teacher_comment"]';
  const reviewOf = () => page.locator(".review-form").evaluate((form) => ({
    comment: form.elements.teacher_comment.value,
    saved: form.elements.teacher_comment.defaultValue,
    status: form.elements.status.value,
  }));
  const activeId = () => page.evaluate(() => import("/state.js").then(({ state }) => state.activeSubmissionId));
  const MEMBERS = "**/api/submissions/*/members";
  const REPORT = "**/api/submissions/*/report";
  const removeMember = () => page.locator(".remove-member-btn").first().click();
  const redrawnAfter = async (act) => {
    await page.locator(".review-form").evaluate((form) => (form.dataset.old = "1"));
    await act();
    await page.waitForSelector(".review-form:not([data-old])");
    await settle();
  };
  const reviewAs = (id, body) => apiPost(admin, `/api/submissions/${id}/review`, { score: null, results_visible: false, ...body });
  for (const [name, url, act] of [
    ["quitar", REMOVE_MEMBER, removeMember],
    ["agregar", MEMBERS, async () => {
      await page.locator(".add-member-select").evaluate((select) => select.append(new Option("Otra persona", "otra", true, true)));
      await page.click(".add-member-btn");
    }],
    ["mover", REPORT, async () => {
      await page.selectOption(".move-subgroup-select", "1");
      await page.click(".move-report-btn");
    }],
    ["resultados", RESULTS, () => page.click('.student-results-form button[type="submit"]')],
  ]) {
    await inReport();
    const id = await activeId();
    await reviewAs(id, { status: "observada", teacher_comment: "Comentario guardado" });
    await inReport();
    await page.fill(COMMENT, `Sin guardar al ${name}`);
    await reviewAs(id, { status: "aprobada", teacher_comment: "Comentario de otra persona" });
    await page.route(url, (route) => route.fulfill({ json: {} }));
    await redrawnAfter(act);
    const review = await reviewOf();
    assert(review.comment === `Sin guardar al ${name}`, `${name}: se perdió el comentario, quedó «${review.comment}»`);
    assert(review.status === "aprobada", `${name}: lo que no se tocó debía quedar como se guardó, vi ${review.status}`);
    await page.unroute(url);
  }

  await page.route(REMOVE_MEMBER, (route) => route.fulfill({ json: {} }));
  await page.route(OWN_REPORT, (route) => route.fulfill({ status: 500, json: { error: "Falla al abrir" } }));
  await removeMember();
  await page.waitForSelector("#submission-load-error");
  await page.unroute(OWN_REPORT);
  await page.click("#submission-load-retry");
  await page.waitForSelector(".review-form");
  await settle();
  assert((await reviewOf()).comment === "Sin guardar al resultados", "al reintentar debía seguir el comentario");

  const reviewed4 = await activeId();
  await page.fill(COMMENT, "Se guarda mientras tanto");
  const slowReview = await holdRoute(page, REVIEW);
  await page.click('.review-form button[type="submit"]');
  await slowReview.arrived;
  const oldReport = { gate: Promise.withResolvers(), ready: Promise.withResolvers(), held: false };
  await page.route(OWN_REPORT, async (route) => {
    if (oldReport.held) return route.fallback();
    oldReport.held = true;
    const response = await route.fetch();
    oldReport.ready.resolve();
    await oldReport.gate.promise;
    await route.fulfill({ response });
  });
  await redrawnAfter(async () => {
    await removeMember();
    await oldReport.ready.promise;
    await Promise.all([page.waitForResponse(REVIEW), slowReview.release()]);
    await settle();
    oldReport.gate.resolve();
  });
  const afterReview = await reviewOf();
  assert(afterReview.comment === "Se guarda mientras tanto" && afterReview.saved === afterReview.comment, `debía verse la corrección guardada, vi ${JSON.stringify(afterReview)}`);
  await page.unroute(OWN_REPORT);
  await page.unroute(REVIEW);
  await page.unroute(REMOVE_MEMBER);

  const others = (await readJson(page, "/api/submissions")).filter((s) => s.course_id === TAUGHT && s.id !== reviewed4);
  assert(others.length > 0, "debía haber otra entrega para comparar");
  await page.fill(COMMENT, "Solo de esta entrega");
  await page.evaluate((id) => import("/submissions.js").then(({ openSubmissionWorkspace }) => openSubmissionWorkspace(id)), others[0].id);
  await page.waitForSelector(".review-form");
  const untouched = await reviewOf();
  assert(untouched.comment === untouched.saved, `no debía pasar el comentario a otra entrega, vi «${untouched.comment}»`);

  step("docente: en el editor de prácticas, si solo falla la recarga dice que se guardó y no invita a repetir");
  const { id: unfinished } = await apiPost(admin, "/api/practices", { name: "Borrador del editor", analysis_kind: "estadistico" });
  await apiPost(admin, `/api/practices/${unfinished}/quantities`, { symbol: "x", name: "Largo", unit: "m", repeated: true, quantity: "longitud" });
  await page.reload();
  await page.waitForSelector(DRAWN.courses[0], { state: "attached" });
  await visit("Prácticas", "practices");
  await page.click(`[data-practice-open][data-practice-id="${unfinished}"]`);
  await page.locator("#new-quantity-form").waitFor({ state: "attached" });
  const DEFINITION = `**/api/practices/${unfinished}/definition`;
  const QUANTITIES = `**/api/practices/${unfinished}/quantities`;
  const ONE_QUANTITY = `${QUANTITIES}/*`;
  const KIND = `**/api/practices/${unfinished}/analysis-kind`;
  const PRACTICES = /\/api\/practices$/;
  const description = '#practice-info-form [name="description"]';
  const newQuantity = { '#new-quantity-form [name="symbol"]': "z", '#new-quantity-form [name="name"]': "Ancho" };
  const editedQuantity = '[data-edit-quantity-form] [name="name"]';
  const failingLoad = (route) => (route.request().method() === "GET" ? route.fulfill({ status: 500, json: { error: "Falla al recargar" } }) : route.fallback());
  const editorSays = async (name, saveUrl, answer, reloadUrl, act, message) => {
    await page.locator(".practice-status").evaluateAll((all) => all.forEach((el) => el.remove()));
    await page.route(saveUrl, (route) => route.fulfill(answer));
    await page.route(reloadUrl, failingLoad);
    await act();
    await page.locator(".practice-status").waitFor();
    const said = await page.locator(".practice-status").textContent();
    assert(said === message, `${name}: debía decir «${message}», dijo «${said}»`);
    assert((await page.inputValue(description)) === "Descripción sin guardar", `${name}: se perdió lo escrito en otro formulario`);
    await page.unroute(saveUrl);
    await page.unroute(reloadUrl);
  };
  await fillAll({ [description]: "Descripción sin guardar", ...newQuantity });
  await editorSays("agregar rechazado", QUANTITIES, { status: 409, json: { error: "Símbolo rechazado" } }, DEFINITION, () => send("#new-quantity-form"), "Símbolo rechazado");
  for (const [selector, value] of Object.entries(newQuantity)) assert((await page.inputValue(selector)) === value, "lo rechazado debía seguir escrito");
  await editorSays("agregar", QUANTITIES, { json: {} }, DEFINITION, () => send("#new-quantity-form"), RELOAD_FAILED);
  for (const selector of Object.keys(newQuantity)) assert((await page.inputValue(selector)) === "", "la magnitud guardada no debía volver al formulario");
  await revealFolds(page, "[data-edit-quantity]");
  await page.locator("[data-edit-quantity]").first().click();
  await page.fill(editedQuantity, "Largo corregido");
  await editorSays("editar", ONE_QUANTITY, { json: {} }, DEFINITION, () => send("[data-edit-quantity-form]"), RELOAD_FAILED);
  assert((await page.inputValue(editedQuantity)) === "Largo corregido", "no debía mostrar el nombre viejo como si no se hubiera guardado");
  await editorSays("borrar", ONE_QUANTITY, { json: {} }, DEFINITION, async () => {
    accept();
    await page.locator("[data-delete-quantity]").first().click();
  }, RELOAD_FAILED);
  await revealFolds(page, "#practice-kind-form");
  await editorSays("tipo de análisis", KIND, { json: {} }, PRACTICES, () => send("#practice-kind-form"), RELOAD_FAILED);

  await clearToasts();
  await fillAll(newQuantity);
  const slowReject = await holdRoute(page, QUANTITIES, "Símbolo rechazado al irse");
  await send("#new-quantity-form");
  await slowReject.arrived;
  await visit("Cursos", "courses");
  await slowReject.release();
  await toastSays("Símbolo rechazado al irse", "desde otra pantalla");
  await page.unroute(QUANTITIES);

  await page.reload();
  await page.waitForSelector(DRAWN.courses[0], { state: "attached" });
  await visit("Prácticas", "practices");
  await page.route(DEFINITION, failingLoad);
  await page.click(`[data-practice-open][data-practice-id="${unfinished}"]`);
  await page.locator("#practice-workspace").getByText("Falla al recargar", { exact: true }).waitFor().catch(() => assert(false, "abrir una práctica no debía decir que se guardó algo"));
  await page.unroute(DEFINITION);

  step("docente: borrar un borrador avisa que se borró aunque ya esté en otra pantalla");
  const { id: kept } = await apiPost(admin, "/api/practices", { name: "Se borra a la vista", analysis_kind: "estadistico" });
  for (const [id, away] of [[unfinished, true], [kept, false]]) {
    await page.reload();
    await page.waitForSelector(DRAWN.courses[0], { state: "attached" });
    await visit("Prácticas", "practices");
    await page.click(`[data-practice-open][data-practice-id="${id}"]`);
    const erasing = await holdRoute(page, `**/api/practices/${id}`);
    accept();
    await page.click("[data-practice-delete]");
    await erasing.arrived;
    if (away) await visit("Cursos", "courses");
    await erasing.release();
    if (away) await toastSays("Borrador eliminado", "desde otra pantalla");
    else {
      await page.locator("#practice-status").getByText("Borrador eliminado").waitFor();
      assert((await page.locator(".toast").count()) === 0, "con el mensaje a la vista no debía repetirse en un aviso");
    }
    await page.unroute(`**/api/practices/${id}`);
  }

  step("docente: borrar un borrador no cierra la práctica que abrió mientras tanto ni borra lo escrito en ella");
  const { id: goes } = await apiPost(admin, "/api/practices", { name: "Se borra despacio", analysis_kind: "estadistico" });
  const { id: stays } = await apiPost(admin, "/api/practices", { name: "Se abre mientras tanto", analysis_kind: "estadistico" });
  await page.reload();
  await page.waitForSelector(DRAWN.courses[0], { state: "attached" });
  await visit("Prácticas", "practices");
  await page.click(`[data-practice-open][data-practice-id="${goes}"]`);
  const slowErase = await holdRoute(page, `**/api/practices/${goes}`);
  accept();
  await page.click("[data-practice-delete]");
  await slowErase.arrived;
  await page.click("#practice-workspace-back");
  await page.click(`[data-practice-open][data-practice-id="${stays}"]`);
  await fillAll({ [description]: "Escrita mientras se borra la otra" });
  await slowErase.release();
  await toastSays("Borrador eliminado", "con otra práctica abierta");
  await settle();
  assert(await page.locator('#practice-workspace h3:text-is("Se abre mientras tanto")').isVisible(), "la otra práctica debía seguir abierta");
  assert((await page.inputValue(description)) === "Escrita mientras se borra la otra", "no debía perderse lo escrito en la otra práctica");
  await page.unroute(`**/api/practices/${goes}`);

  step("admin: si cambia el rol de alguien sin cursos, la ficha se cierra y avisa que se guardó");
  await apiPost(admin, "/api/users", { email: "cambia-de-rol@quantify.local", password: PERSON.password, display_name: "Cambia De Rol", role: "estudiante" });
  await admin.reload();
  await admin.waitForSelector("#app-shell:not(.hidden)");
  await admin.click('.tab[data-view="students"]:visible');
  await admin.locator('#student-directory tr:has-text("Cambia De Rol") [data-student-open]').click();
  await admin.selectOption('#student-profile-form [name="role"]', "docente");
  await admin.click('#student-profile-form button[type="submit"]');
  await admin.locator("#student-workspace .workspace-head").getByText("- docente").waitFor();
  assert(await admin.locator("#student-course-form").isVisible(), "la ficha debía seguir abierta y ofrecer inscribir a la cuenta docente");
  await admin.selectOption('#student-profile-form [name="role"]', "admin");
  await admin.click('#student-profile-form button[type="submit"]');
  await admin.locator(".toast").getByText("Cambios guardados").waitFor({ timeout: 10_000 }).catch(() => assert(false, "debía avisar que se guardó el cambio de rol"));
  assert(await admin.locator("#student-workspace").isHidden(), "la ficha debía cerrarse");

  step("ambos roles: el permiso de administrar se actualiza aunque la respuesta sea del otro lado");
  await page.reload();
  await page.waitForSelector(DRAWN.submissions[0]);
  await page.waitForSelector(nav, { state: "attached" });
  for (const allowed of [false, true]) {
    await page.route(TAKE_CONTEXT.url, async (route) => {
      if (!askedFrom("take")(route.request())) return route.fallback();
      const response = await route.fetch();
      await route.fulfill({ response, json: { ...(await response.json()), can_manage: allowed } });
    });
    const shown = await page.evaluate(async () => {
      await (await import("/academic.js")).loadAcademic("take");
      return document.documentElement.hasAttribute("data-can-manage");
    });
    assert(shown === allowed, `el permiso debía quedar en ${allowed}`);
    await page.unroute(TAKE_CONTEXT.url);
  }

  step("ambos roles: si la opción elegida ya no existe, no se elige otra en su lugar");
  const extraInstitutes = [];
  for (const n of [1, 2]) {
    const extra = await apiPost(admin, "/api/academic/institutes", { name: `Instituto extra ${n}` });
    await apiPost(admin, `/api/academic/institutes/${extra.id}/staff`, { user_id: person.id, manager: true });
    extraInstitutes.push(extra.id);
  }
  const leaves = await apiPost(admin, "/api/users", { email: "se-va@quantify.local", password: PERSON.password, display_name: "Docente que se va", role: "docente" });
  await apiPost(admin, `/api/academic/institutes/${institute}/staff`, { user_id: leaves.id });
  await page.reload();
  await page.waitForSelector(DRAWN.submissions[0]);
  const redrawnWith = async (type, change) => {
    await visit("Mis entregas", "submissions");
    const held = await holdList(page, TEACH_CONTEXT);
    await visit("Cursos", "courses");
    await held.arrived;
    await type();
    await change();
    await held.release();
    await page.unroute(TEACH_CONTEXT.url);
  };
  const staffSelect = '#course-staff-form [name="user_id"]';
  const manages = '#course-staff-form [name="manager"]';
  await redrawnWith(async () => {
    await openCourse();
    await revealFolds(page, staffSelect);
    await page.selectOption(staffSelect, leaves.id);
    await page.check(manages);
  }, () => apiPost(admin, `/api/academic/institutes/${institute}/staff/remove`, { user_id: leaves.id }));
  await page.waitForFunction(([selector, id]) => ![...document.querySelector(selector).options].some((option) => option.value === id), [staffSelect, leaves.id]);
  assert((await page.inputValue(staffSelect)) === "", "no debía quedar elegido otro docente");
  assert(!(await page.isChecked(manages)), "«Administra el curso» no debía pasar a otro docente");
  assert(!(await page.locator("#course-staff-form").evaluate((form) => form.checkValidity())), "no debía poder agregar sin elegir docente");

  const courseInstitute = '#course-create-form [name="institute_id"]';
  const courseName = '#course-create-form [name="name"]';
  const withoutInstitute = (id) => page.waitForFunction(([selector, gone]) => ![...document.querySelector(selector).options].some((option) => option.value === gone), [courseInstitute, id]);
  await redrawnWith(async () => {
    await revealFolds(page, courseInstitute);
    await page.selectOption(courseInstitute, extraInstitutes[0]);
    await page.fill(courseName, "Curso de otro instituto");
  }, () => apiPost(admin, `/api/academic/institutes/${extraInstitutes[0]}/staff/remove`, { user_id: person.id }));
  await withoutInstitute(extraInstitutes[0]);
  assert((await page.inputValue(courseInstitute)) === "" && (await page.inputValue(courseName)) === "", "el curso nuevo no debía pasar a otro instituto");
  await redrawnWith(() => page.fill(courseName, "Escrito después"), () => apiPost(admin, `/api/academic/institutes/${institute}`, { name: "Instituto renombrado" }));
  await page.waitForFunction((selector) => [...document.querySelector(selector).options].some((option) => option.textContent === "Instituto renombrado"), courseInstitute);
  assert((await page.inputValue(courseInstitute)) === "" && (await page.inputValue(courseName)) === "Escrito después", "otra recarga no debía elegir un instituto ni borrar lo escrito");
  await page.fill(courseName, "");
  await apiPost(admin, `/api/academic/institutes/${extraInstitutes[1]}/staff/remove`, { user_id: person.id });
  await page.reload();
  await page.waitForSelector(DRAWN.submissions[0]);

  step("ambos roles: la recarga de fondo no saca el foco del menú de prácticas");
  const reloadsMenu = async (change = async () => {}) => {
    await visit("Entregas", "submissions");
    await page.waitForLoadState("networkidle");
    const held = await holdList(page, TAKE_CONTEXT);
    await visit("Mis entregas", "submissions");
    await held.arrived;
    await change();
    await page.locator(nav).evaluate((el) => (el.dataset.old = "1"));
    await page.focus(nav);
    await held.release();
    await page.waitForLoadState("networkidle");
    await page.unroute(TAKE_CONTEXT.url);
    const focused = await page.evaluate(() => document.activeElement?.dataset.practiceId);
    assert(focused === PRACTICE, `el foco debía seguir en la práctica, vi ${focused}`);
  };
  await reloadsMenu();
  assert((await page.locator(nav).getAttribute("data-old")) === "1", "sin cambios no debía rehacer el menú");
  await reloadsMenu(() => apiPost(admin, `/api/academic/courses/${taken.id}/practices`, { practice_id: "para-habilitar-1" }));
  await page.waitForSelector('#practice-nav-children [data-practice-id="para-habilitar-1"]', { state: "attached" });

  step("ambos roles: si cambian los permisos, el menú y el lado los siguen");
  let flags = {};
  let sessionFlags = {};
  const withFlags = async (route) => {
    const response = await route.fetch();
    const body = await response.json();
    if (body.user) Object.assign(body.user, flags, sessionFlags);
    else Object.assign(body, flags);
    await route.fulfill({ response, json: body });
  };
  await page.route("**/api/auth/profile", withFlags);
  await page.route("**/api/auth/me", withFlags);
  const saveProfile = async (name) => {
    await page.fill("#account-display-name", name);
    await page.click('#account-profile-form button[type="submit"]');
    await page.waitForFunction(() => document.querySelector("#account-status").textContent === "Cambios guardados");
  };
  const menu = async (teaches, takes) => {
    await page.waitForFunction(
      ([teach, take]) => {
        const shown = (view) => Boolean(document.querySelector(view)?.offsetParent);
        return shown('.tab[data-view="gradebook"]') === teach && shown('.tab[data-view="grades"]') === take && shown(".nav-side-title") === (teach && take);
      },
      [teaches, takes],
    );
    assert(await page.locator("#account-view.active").count(), "debía seguir en Datos");
  };
  await visit("Datos", "account");
  await saveProfile("Con ambos");
  await menu(true, true);
  flags = { takes: false };
  await saveProfile("Solo enseña");
  await menu(true, false);
  assert(await page.locator("#account-default-group").isHidden(), "sin cursos que cursar no debía elegir grupo");
  await visit("Entregas", "submissions");
  await page.waitForSelector(DRAWN.submissions[0]);
  await visit("Datos", "account");
  flags = {};
  await saveProfile("Otra vez ambos");
  await menu(true, true);
  await page.waitForSelector(nav, { state: "attached" });
  await page.waitForSelector(`#account-default-group option[value="${group.id}"]`, { state: "attached" });
  flags = { teaches: false };
  await saveProfile("Solo cursa");
  await menu(false, true);
  flags = {};
  await saveProfile("Otra vez con ambos");
  await menu(true, true);
  sessionFlags = { teaches: false };
  await saveProfile("Dejó de enseñar");
  await menu(false, true);
  sessionFlags = {};
  await saveProfile("Volvió a enseñar");
  await menu(true, true);

  const session = () => page.evaluate(async () => {
    await (await import("/forms.js")).refreshOwnSubgroups();
    return [document.querySelector("#session-user").textContent, document.documentElement.hasAttribute("data-is-admin")].join("|");
  });
  sessionFlags = { role: "admin", display_name: "Nombre nuevo" };
  assert((await session()) === "Nombre nuevo (admin)|true", "el nombre, el rol y los permisos debían seguir a la cuenta");
  sessionFlags = {};
  assert((await session()).endsWith("(docente)|false"), "al volver a docente debía dejar de verse como admin");

  await visit("Entregas", "submissions");
  await page.click(DRAWN.submissions[0]);
  await page.waitForSelector(".review-form");
  await visit("Mis entregas", "submissions");
  sessionFlags = { takes: false };
  await page.evaluate(() => import("/forms.js").then((m) => m.refreshOwnSubgroups()));
  await page.waitForSelector(DRAWN.submissions[0]);
  assert((await activeTabs()).join() === "Entregas", `debía pasar a Entregas, vi ${await activeTabs()}`);
  sessionFlags = {};
  await visit("Datos", "account");
  await saveProfile("Vuelve a enseñar");
  await menu(true, true);
  await visit("Grupos", "groups");
  await page.click(`#group-directory [data-group-open][data-group-id="${taughtGroup}"]`);
  const card = page.locator("#group-board [data-board-user]").first();
  const from = await card.evaluate((el) => el.closest("[data-board-column]").dataset.boardColumn);
  await card.dragTo(page.locator(`#group-board [data-board-column="${from === "2" ? 3 : 2}"]`));
  await page.locator("#group-board .board-card.pending").first().waitFor();
  const asked = [];
  const refuse = (dialog) => {
    asked.push(dialog.message());
    return dialog.dismiss();
  };
  page.on("dialog", refuse);
  sessionFlags = { teaches: false };
  await page.evaluate(() => import("/forms.js").then((m) => m.refreshOwnSubgroups()));
  await page.waitForFunction(() => document.querySelector("#submissions-view.active")).catch(() => assert(false, `debía salir del tablero, preguntó ${asked}`));
  assert(asked.length === 0, `no debía preguntar por el tablero, preguntó ${asked}`);
  assert((await activeTabs()).join() === "Mis entregas", `debía pasar a Mis entregas, vi ${await activeTabs()}`);
  page.off("dialog", refuse);
  sessionFlags = {};
  await visit("Datos", "account");
  await saveProfile("Ambos de nuevo");
  await menu(true, true);

  const lateMe = await holdRoute(page, "**/api/auth/me");
  await page.fill("#account-display-name", PERSON_NAME);
  await page.click('#account-profile-form button[type="submit"]');
  await lateMe.arrived;
  await page.waitForFunction(() => document.querySelector("#account-status").textContent === "Cambios guardados");
  await page.fill("#account-display-name", "Escrito mientras tanto");
  await lateMe.release();
  await page.waitForLoadState("networkidle");
  assert((await page.inputValue("#account-display-name")) === "Escrito mientras tanto", "no debía perderse lo escrito en Datos");
  await page.unroute("**/api/auth/me");
  await page.unroute("**/api/auth/profile");

  step("el menú nombra sus grupos solo para quien tiene ambos roles");
  const named = (target) => target.locator(".nav-side").evaluateAll((els) => els.map((el) => [el.getAttribute("role"), el.getAttribute("aria-labelledby")].join()));
  const both = await named(page);
  assert(both.join(" ") === "group,nav-teach-title group,nav-take-title", `debía nombrar los dos grupos, vi ${both}`);
  const single = await named(admin);
  assert(single.every((el) => el === ","), `con un solo rol no debía haber grupos, vi ${single}`);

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
