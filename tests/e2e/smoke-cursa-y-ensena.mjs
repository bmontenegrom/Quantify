import { ADMIN, STUDENT, TEACHER, apiPost, assert, coursesLoaded, holdList, holdRoute, revealFolds, step, withE2E } from "./lib.mjs";

const TAUGHT = "fisica-experimental-i-2026";
const TAKEN_NAME = "Curso que cursa";
const FOREIGN_NAME = "Curso de otra cátedra";
const PASSWORD = "clave-segura";
const PERSON = { email: "ambos@quantify.local", password: PASSWORD };
const PERSON_NAME = "Persona Con Ambos Roles";
const MATE = { email: "companera@quantify.local", password: PASSWORD };
const CANCELS = { email: "cancela@quantify.local", password: PASSWORD };
const ONLY_TAKES = { email: "solo-cursa@quantify.local", password: PASSWORD };
const ONLY_TEACHES = { email: "solo-ensena@quantify.local", password: PASSWORD };

const TEACH_TABS = ["Entregas", "Cargar notas", "Asistencia", "Estudiantes", "Grupos", "Cursos"];
const MANAGER_TABS = ["Usuarios", "Prácticas", "Instrumentos"];
const TAKE_TABS = ["Mis entregas", "Notas"];

const readJson = (page, url) => page.evaluate(async (u) => (await fetch(u)).json(), url);
const row = (id) => `#submission-list .submission-item[data-id="${id}"]`;
const READING = "#measurement-fields input[type=number], #measurement-fields input[type=text]";

const visit = async (page, tab, view) => {
  await page.click(`.tab:text-is("${tab}"):visible`);
  await page.waitForFunction(
    ([name, id]) => document.querySelector(`#${id}-view.active`) && document.querySelector(".tab.active")?.textContent === name,
    [tab, view],
  );
};

await withE2E({ port: process.env.E2E_PORT ?? "8243", dbName: "quantify-cursa-y-ensena.db" }, async ({ login }) => {
  step("admin: prepara una persona que enseña en un curso y cursa otros dos");
  const { page: admin } = await login(ADMIN, "admin");
  const context = await readJson(admin, "/api/academic/context");
  const taughtCourse = context.courses.find((c) => c.id === TAUGHT);
  const institute = taughtCourse.institute_id;
  const teacher = context.teachers.find((t) => t.email === TEACHER.email);
  const newCourse = (name) => apiPost(admin, "/api/academic/courses", { name, term: "2026", institute_id: institute });
  const newUser = (creds, display_name, role = "estudiante") => apiPost(admin, "/api/users", { ...creds, display_name, role });
  const enroll = (course, user) => apiPost(admin, `/api/academic/courses/${course.id}/members`, { user_id: user.id });
  const makeTeacher = (user, creds, display_name) => apiPost(admin, `/api/users/${user.id}`, { email: creds.email, display_name, role: "docente" });

  const taken = await newCourse(TAKEN_NAME);
  const foreign = await newCourse(FOREIGN_NAME);
  await apiPost(admin, `/api/academic/courses/${taken.id}/staff`, { user_id: teacher.id, manager: true });
  const group = await apiPost(admin, `/api/academic/courses/${taken.id}/groups`, { name: "Grupo que cursa", subgroup_count: 4 });
  const person = await newUser(PERSON, PERSON_NAME);
  const mate = await newUser(MATE, "Compañera de curso");
  const onlyTakes = await newUser(ONLY_TAKES, "Solo cursa");
  for (const user of [person, mate, onlyTakes]) {
    await enroll(taken, user);
    await apiPost(admin, `/api/academic/groups/${group.id}/members`, { user_id: user.id });
  }
  await enroll(foreign, person);
  await makeTeacher(person, PERSON, PERSON_NAME);
  await makeTeacher(onlyTakes, ONLY_TAKES, "Solo cursa");
  const onlyTeaches = await newUser(ONLY_TEACHES, "Solo enseña", "docente");
  for (const user of [person, onlyTeaches]) {
    await apiPost(admin, `/api/academic/institutes/${institute}/staff`, { user_id: user.id });
    await apiPost(admin, `/api/academic/courses/${TAUGHT}/staff`, { user_id: user.id });
  }
  const practices = [];
  for (const name of ["Largo de la mesa", "Ancho de la mesa"]) {
    const { id } = await apiPost(admin, "/api/practices", { name, analysis_kind: "estadistico" });
    const quantity = await apiPost(admin, `/api/practices/${id}/quantities`, { symbol: "x", name: "Largo", unit: "m", repeated: true, quantity: "longitud" });
    await apiPost(admin, `/api/practices/${id}/results`, { symbol: "y", name: "Doble", unit: "m", formula: "2*x", is_final: true });
    await apiPost(admin, `/api/practices/${id}/status`, { status: "publicada" });
    await apiPost(admin, `/api/academic/courses/${taken.id}/practices`, { practice_id: id });
    practices.push({ id, name, quantity });
  }
  const [own, shared] = practices;
  const reports = await apiPost(admin, "/api/grades/categories", { course_id: taken.id, kind: "informe", name: "Informes", equal_items: true, total_points: 10 });
  await apiPost(admin, "/api/grades/components", { category_id: reports.id, name: "Informe de largo", max_points: 10, practice_id: own.id });
  const exams = await apiPost(admin, "/api/grades/categories", { course_id: taken.id, kind: "parcial", name: "Parciales", equal_items: true, total_points: 10 });
  const exam = await apiPost(admin, "/api/grades/components", { category_id: exams.id, name: "Primer parcial", max_points: 10 });

  step("con un solo rol el menú es el de siempre, sin títulos de sección");
  const menuOf = async (creds, who) => {
    const { page, context: session } = await login(creds, who);
    await coursesLoaded(page);
    await page.waitForLoadState("networkidle");
    const menu = {
      tabs: await page.locator(".nav .tab:visible").allTextContents(),
      titles: await page.locator(".nav-side-title:visible").count(),
      active: await page.locator(".tab.active").allTextContents(),
    };
    await session.close();
    assert(menu.titles === 0, `${who}: no debía ver títulos de sección`);
    return menu;
  };
  const expectMenu = async (creds, who, tabs, active) => {
    const menu = await menuOf(creds, who);
    assert(menu.tabs.join() === tabs.join(), `${who}: debía ver ${tabs}, vi ${menu.tabs}`);
    assert(menu.active.join() === active, `${who}: debía abrir en ${active}, vi ${menu.active}`);
  };
  const enabled = [...new Set(taughtCourse.practices.map((p) => p.name))];
  await expectMenu(STUDENT, "estudiante", [...enabled, ...TAKE_TABS, "Datos"], "Mis entregas");
  await expectMenu(ONLY_TEACHES, "docente no inscripto", [...TEACH_TABS, "Datos"], "Entregas");
  await expectMenu(ADMIN, "admin (menú)", [...TEACH_TABS, ...MANAGER_TABS, "Datos"], "Entregas");
  const studentMenu = [...practices.map((p) => p.name).sort((a, b) => a.localeCompare(b, "es")), ...TAKE_TABS, "Datos"];
  await expectMenu(MATE, "compañera", studentMenu, "Mis entregas");
  await expectMenu(ONLY_TAKES, "docente que solo cursa", studentMenu, "Mis entregas");

  step("ambos roles: elige grupo y subgrupo en «Datos» viniendo de una pantalla de docente");
  const { page } = await login(PERSON, "ambos roles");
  page.setDefaultTimeout(15_000);
  page.on("dialog", (dialog) => dialog.accept());
  await coursesLoaded(page);
  await visit(page, "Grupos", "groups");
  await visit(page, "Datos", "account");
  await page.waitForSelector(`#account-default-group option[value="${group.id}"]`, { state: "attached" });
  const offered = await page.locator("#account-default-group option").allTextContents();
  assert(offered.length > 1 && !offered.some((text) => text.includes(taughtCourse.name)), `solo debía ofrecer grupos donde cursa, vi ${offered}`);
  await page.selectOption("#account-default-group", group.id);
  await page.selectOption("#account-default-subgroup", "2");
  await page.click('#account-profile-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelector("#account-status").textContent === "Cambios guardados");
  await page.reload();
  await coursesLoaded(page);
  await visit(page, "Entregas", "submissions");
  await visit(page, "Datos", "account");
  await page.waitForFunction(
    (id) => document.querySelector("#account-default-group").value === id && document.querySelector("#account-default-subgroup").value === "2",
    group.id,
  );

  step("ambos roles: el borrador a medio escribir sigue al volver de «Donde enseño»");
  const openPractice = async ({ id }) => {
    await page.click(`#practice-nav-children [data-practice-id="${id}"]`);
    await page.waitForSelector("#practica-view.active");
    await page.waitForSelector(`#measurement-fields[data-practice-id="${id}"]`);
  };
  await openPractice(own);
  const readings = page.locator(READING);
  await readings.first().fill("1.25");
  await page.fill("#student-comment", "Observación a medio escribir");
  await visit(page, "Entregas", "submissions");
  await page.waitForSelector("#submission-list .submission-item");
  await openPractice(own);
  assert((await readings.first().inputValue()) === "1.25", `debía seguir la medida, vi ${await readings.first().inputValue()}`);
  assert((await page.inputValue("#student-comment")) === "Observación a medio escribir", "debía seguir la observación");

  step("ambos roles: entrega la práctica con el formulario y la ve solo en «Mis entregas»");
  assert((await page.inputValue("#subgroup-select")) === "2", "debía entregar con el subgrupo elegido en «Datos»");
  for (const [index, value] of ["1.25", "1.27", "1.26"].entries()) await readings.nth(index).fill(value);
  const [answer] = await Promise.all([
    page.waitForResponse((r) => r.url().endsWith("/api/submissions/form")),
    page.click("#submit-button"),
  ]);
  assert(answer.ok(), `la entrega debía guardarse: ${await answer.text()}`);
  const submission = await answer.json();
  await page.waitForSelector('#submit-status:has-text("Entrega guardada")');
  await visit(page, "Mis entregas", "submissions");
  await page.waitForSelector(row(submission.id), { state: "attached" });
  await visit(page, "Entregas", "submissions");
  await page.waitForSelector("#submission-list .submission-item", { state: "attached" });
  await page.waitForLoadState("networkidle");
  assert((await page.locator(row(submission.id)).count()) === 0, "la entrega propia no debía estar en «Entregas»");

  step("ambos roles: guardar los cambios de una entrega no vuelve a ella si se fue durante la recarga");
  const OWN_LIST = { url: /\/api\/submissions$/, side: "take" };
  const startEdit = async () => {
    await visit(page, "Mis entregas", "submissions");
    await page.click(row(submission.id));
    await page.click(".edit-submission-btn");
    await page.waitForSelector(`#measurement-fields[data-practice-id="${own.id}"]`);
    await page.waitForSelector('#submit-button:has-text("Guardar cambios")');
  };
  const settled = async () => {
    await page.waitForLoadState("networkidle");
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  };
  const activeTab = () => page.locator(".tab.active").allTextContents().then((tabs) => tabs.join());
  await startEdit();
  const heldList = await holdList(page, OWN_LIST);
  await page.click("#submit-button");
  await heldList.arrived;
  await visit(page, "Notas", "grades");
  await heldList.release();
  await settled();
  assert((await activeTab()) === "Notas" && (await page.locator("#grades-view.active").count()) === 1, `debía seguir en «Notas», vi ${await activeTab()}`);
  await page.unroute(OWN_LIST.url);

  step("ambos roles: si los cambios se guardaron y falla la lista, el mensaje dice que se guardaron");
  await startEdit();
  await page.route(OWN_LIST.url, (route) => route.fulfill({ status: 500, json: { error: "Falla al recargar" } }));
  await page.click("#submit-button");
  await page.waitForSelector('#submit-status:has-text("Se guardó, pero no se pudieron actualizar los datos")');
  await page.unroute(OWN_LIST.url);
  await page.click("#submit-button");
  await page.waitForSelector("#submissions-view.active .edit-submission-btn");

  step("ambos roles: cancelar una entrega no lleva al formulario si ya se fue");
  const cancelled = Promise.withResolvers();
  const cancelling = Promise.withResolvers();
  const CANCEL = `**/api/submissions/${submission.id}?attachments=*`;
  await page.route(CANCEL, async (route) => {
    cancelling.resolve();
    await cancelled.promise;
    await route.fulfill({ json: {} });
  });
  await page.click(".cancel-submission-btn");
  await cancelling.promise;
  await visit(page, "Notas", "grades");
  cancelled.resolve();
  await page.locator('.toast:has-text("Entrega cancelada: tus valores quedaron en el borrador")').waitFor();
  await settled();
  assert((await activeTab()) === "Notas", `debía seguir en «Notas», vi ${await activeTab()}`);
  await page.unroute(CANCEL);

  step("ambos roles: en «Notas» ve solo lo suyo, y la nota del informe recién cuando se aprueba");
  const { page: other } = await login(TEACHER, "docente");
  other.setDefaultTimeout(15_000);
  other.on("dialog", (dialog) => dialog.accept());
  await apiPost(other, "/api/grades/scores", { component_id: exam.id, student_id: person.id, raw_points: 6.5 });
  await apiPost(other, "/api/grades/scores", { component_id: exam.id, student_id: mate.id, raw_points: 3.75 });
  const review = (status) => apiPost(other, `/api/submissions/${submission.id}/review`, { status, score: 8.25, teacher_comment: "", results_visible: false });
  const gradeRows = async () => {
    const [grades] = await Promise.all([
      page.waitForResponse((r) => new URL(r.url()).pathname === "/api/grades"),
      visit(page, "Notas", "grades"),
    ]);
    await grades.finished();
    await page.waitForFunction(() => document.querySelectorAll("#student-grades .grade-course").length === 2);
    return page.locator("#student-grades").innerText();
  };
  await review("observada");
  await visit(page, "Mis entregas", "submissions");
  await page.click(row(submission.id));
  await page.waitForSelector(".teacher-comment-head, #submission-detail-body .status");
  assert((await page.locator(".teacher-comment-score").count()) === 0, "no debía ver el puntaje sin aprobar");
  const before = await gradeRows();
  assert(before.includes(TAKEN_NAME) && before.includes(FOREIGN_NAME) && !before.includes(taughtCourse.name), `solo debía ver los cursos que cursa: ${before}`);
  assert(before.includes("6,5 / 10"), `debía ver su parcial: ${before}`);
  assert(!before.includes("3,75") && !before.includes("Compañera"), "no debía ver notas de otra persona");
  assert(!before.includes("8,25"), "no debía ver el puntaje antes de la aprobación");
  await review("aprobada");
  await visit(page, "Entregas", "submissions");
  await gradeRows();
  await page.waitForFunction(() => document.querySelector("#student-grades").innerText.includes("8,25 / 10"));

  step("ambos roles: acepta una invitación desde «Entregas» sin perder la lista de docente");
  await apiPost(other, `/api/academic/groups/${group.id}/subgroups`, { assignments: [{ user_id: mate.id, subgroup_number: 2 }] });
  const { page: matePage } = await login(MATE, "compañera");
  const report = await apiPost(matePage, "/api/submissions/form", {
    course_id: taken.id,
    group_id: group.id,
    practice_id: shared.id,
    measurements: [{ quantity_id: shared.quantity.id, instrument_id: null, scale_id: null, values: [1, 1.01, 0.99], operator_replicas: null, given_u: null }],
  });
  await page.reload();
  await visit(page, "Entregas", "submissions");
  const accept = page.locator(`.accept-invitation-btn[data-id="${report.id}"]`);
  await accept.waitFor();
  await page.waitForSelector("#submission-list .submission-item", { state: "attached" });
  await page.waitForLoadState("networkidle");
  const listed = () => page.locator("#submission-list .submission-item").evaluateAll((items) => items.map((i) => i.dataset.id).join());
  const taught = await listed();
  await accept.click();
  await page.locator(".toast").getByText("El informe está en «Mis entregas»").waitFor({ timeout: 10_000 }).catch(() => assert(false, "debía avisar dónde quedó el informe aceptado"));
  await page.waitForSelector("#invitation-banner", { state: "hidden" });
  await page.waitForLoadState("networkidle");
  assert((await page.locator(".tab.active").textContent()) === "Entregas" && (await listed()) === taught, "debía seguir la lista de «Entregas»");
  assert(!(await page.locator("#submissions-view").innerText()).includes(TAKEN_NAME), "el informe aceptado no debía dibujarse en «Entregas»");
  await visit(page, "Mis entregas", "submissions");
  await page.waitForSelector(row(report.id), { state: "attached" });

  step("ambos roles: ida y vuelta con listas demoradas, sin ver nunca un curso de la otra sección");
  await page.evaluate(
    ({ teach, take }) => {
      window.mixed = [];
      window.framesSeen = { teach: 0, take: 0 };
      const look = () => {
        const { side } = document.querySelector(".tab.active")?.dataset ?? {};
        if (side) {
          window.framesSeen[side] += 1;
          const text = document.querySelector(".view.active").innerText;
          for (const name of side === "teach" ? take : teach) if (text.includes(name)) window.mixed.push(`${side}: ${name}`);
        }
        requestAnimationFrame(look);
      };
      look();
    },
    { teach: [taughtCourse.name], take: [TAKEN_NAME, FOREIGN_NAME] },
  );
  const backAndForth = async (list, [tab, view], [otherTab, otherView], drawn) => {
    await visit(page, otherTab, otherView);
    await page.waitForSelector(drawn, { state: "attached" });
    await page.waitForLoadState("networkidle");
    const held = await holdList(page, list);
    await visit(page, tab, view);
    await held.arrived;
    await visit(page, otherTab, otherView);
    await page.waitForSelector(drawn, { state: "attached" });
    await held.release();
    await page.unroute(list.url);
    await page.waitForLoadState("networkidle");
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  };
  const TAUGHT_LIST = "#submission-list .submission-item";
  const ENTREGAS = ["Entregas", "submissions"];
  const MIS_ENTREGAS = ["Mis entregas", "submissions"];
  const CARGAR = ["Cargar notas", "gradebook"];
  const NOTAS = ["Notas", "grades"];
  await backAndForth({ url: /\/api\/submissions$/, side: "take" }, MIS_ENTREGAS, ENTREGAS, TAUGHT_LIST);
  await backAndForth({ url: /\/api\/submissions$/, side: "teach" }, ENTREGAS, MIS_ENTREGAS, row(report.id));
  await backAndForth({ url: /\/api\/grades$/, side: "take" }, NOTAS, CARGAR, "#teacher-gradebook .grade-input, #teacher-gradebook > section");
  await backAndForth({ url: /\/api\/grades$/, side: "teach" }, CARGAR, NOTAS, "#student-grades .grade-course");
  await backAndForth({ url: /\/api\/academic\/context$/, side: "take" }, NOTAS, ["Cursos", "courses"], `#course-catalog [data-course-id="${TAUGHT}"]`);
  await backAndForth({ url: /\/api\/academic\/context$/, side: "teach" }, ["Grupos", "groups"], MIS_ENTREGAS, row(report.id));
  const { mixed, framesSeen } = await page.evaluate(() => ({ mixed: window.mixed, framesSeen: window.framesSeen }));
  assert(framesSeen.teach > 0 && framesSeen.take > 0, `debía mirar los dos lados: ${JSON.stringify(framesSeen)}`);
  assert(mixed.length === 0, `se vieron cursos de la otra sección: ${[...new Set(mixed)]}`);

  step("docente del curso: «Editar» abre la ficha de esa persona desde el grupo y desde «Estudiantes»");
  await other.reload();
  await coursesLoaded(other);
  const offeredCourses = (on) => on.locator("#student-course-form option").allTextContents();
  const recordShown = async () => {
    await other.waitForSelector(`#student-workspace h3:text-is("${PERSON_NAME}")`);
    await other.waitForSelector("#student-grades-panel .grade-input");
    const text = await other.locator("#student-workspace").textContent();
    assert(text.includes(TAKEN_NAME) && text.includes("Grupo que cursa"), `la ficha debía mostrar el curso y el grupo: ${text}`);
    assert(!text.includes(FOREIGN_NAME) && !text.includes(taughtCourse.name), "la ficha solo debía mostrar cursos donde enseña quien la abre y cursa la persona");
    const grades = await other.locator("#student-grades-panel .grade-input").evaluateAll((inputs) => inputs.map((i) => i.value));
    assert(grades.includes("6.5") && grades.includes("8.25"), `la ficha debía mostrar sus notas, vi ${grades}`);
    assert((await offeredCourses(other)).join() === "Sin cursos disponibles", `no debía ofrecer el curso que cursa ni el que enseña, vi ${await offeredCourses(other)}`);
    assert((await other.locator("#student-group-form").count()) === 1, "debía poder asignarle un grupo");
  };
  await visit(other, "Grupos", "groups");
  await other.click(`#group-directory [data-group-open][data-group-id="${group.id}"]`);
  await other.click(`#group-members [data-student-open][data-student-id="${person.id}"]`);
  await recordShown();
  await visit(other, "Estudiantes", "students");
  await other.click(`#student-directory [data-student-open][data-student-id="${mate.id}"]`);
  await other.locator("#student-course-form").waitFor({ state: "attached" });
  assert((await offeredCourses(other)).join() === `${taughtCourse.name} (${taughtCourse.term})`, `a quien no enseña ahí sí debía ofrecerle el curso, vi ${await offeredCourses(other)}`);
  await visit(other, "Estudiantes", "students");
  await other.click(`#student-directory [data-student-open][data-student-id="${person.id}"]`);
  await recordShown();

  step("docente del curso: «Agregar docente» no ofrece a quien está inscripto");
  const staffOptions = async () => {
    await visit(other, "Cursos", "courses");
    await other.click(`#course-catalog [data-course-open][data-course-id="${taken.id}"]`);
    await revealFolds(other, "#course-staff-form");
    return other.locator('#course-staff-form [name="user_id"] option').allTextContents();
  };
  const candidates = await staffOptions();
  assert(candidates.includes("Solo enseña") && !candidates.includes(PERSON_NAME), `debía ofrecer solo a quien no cursa, vi ${candidates}`);
  await apiPost(admin, `/api/academic/courses/${taken.id}/staff`, { user_id: onlyTeaches.id });
  await other.reload();
  await coursesLoaded(other);
  const none = await staffOptions();
  assert(none.join() === "Sin docentes disponibles", `no debía quedar nadie para agregar, vi ${none}`);

  step("docente del curso: al dar de baja de su último curso visible la ficha sigue abierta y avisa");
  await visit(other, "Estudiantes", "students");
  await other.click(`#student-directory [data-student-open][data-student-id="${onlyTakes.id}"]`);
  await other.click(`#student-workspace [data-unenroll][data-course-id="${taken.id}"]`);
  const removed = other.locator("#student-groups-panel").getByText("Estudiante dado de baja del curso");
  await removed.waitFor();
  assert(await removed.evaluate((el) => { const box = el.getBoundingClientRect(); return box.top >= 0 && box.bottom <= window.innerHeight; }), "el aviso debía quedar a la vista, sin desplazarse");
  assert((await other.locator("#student-groups-panel").textContent()).includes("Sin cursos"), "la ficha debía mostrar que ya no cursa");
  assert((await other.locator(`#student-directory [data-student-id="${onlyTakes.id}"]`).count()) === 1, "la cuenta docente debía seguir en el listado");
  assert((await other.locator('.toast[data-kind="error"]').count()) === 0, "no debía mostrar ningún error");

  step("estudiante: cancela una entrega y se va; el subgrupo queda libre y el formulario abierto recupera los valores");
  const canceller = await newUser(CANCELS, "Cancela y se va");
  await enroll(taken, canceller);
  await apiPost(admin, `/api/academic/groups/${group.id}/members`, { user_id: canceller.id });
  const { page: leaving } = await login(CANCELS, "cancela y se va");
  leaving.setDefaultTimeout(15_000);
  leaving.on("dialog", (dialog) => dialog.accept());
  const ownPractice = `#practice-nav-children [data-practice-id="${own.id}"]`;
  const cancelThen = async (readings, leave) => {
    await apiPost(leaving, `/api/academic/groups/${group.id}/practice-subgroup`, { practice_id: own.id, subgroup_number: 3 });
    const sent = await apiPost(leaving, "/api/submissions/form", {
      course_id: taken.id,
      group_id: group.id,
      practice_id: own.id,
      measurements: [{ quantity_id: own.quantity.id, instrument_id: null, scale_id: null, values: readings, operator_replicas: null, given_u: null }],
    });
    await apiPost(admin, `/api/submissions/${sent.id}/report`, { group_id: group.id, subgroup_number: 4 });
    await leaving.reload();
    await coursesLoaded(leaving);
    await visit(leaving, "Mis entregas", "submissions");
    await leaving.click(row(sent.id));
    const url = `**/api/submissions/${sent.id}?attachments=*`;
    const held = await holdRoute(leaving, url);
    await leaving.click(".cancel-submission-btn");
    await held.arrived;
    await leave();
    await held.release();
    await leaving.locator('.toast:has-text("Entrega cancelada: tus valores quedaron en el borrador")').waitFor();
    await leaving.waitForLoadState("networkidle");
    await leaving.unroute(url);
  };
  const recovered = async (when, readings) => {
    await leaving.waitForSelector(`#measurement-fields[data-practice-id="${own.id}"]`).catch(() => assert(false, `${when}: el formulario debía volver a cargarse`));
    const seen = (await leaving.locator(READING).evaluateAll((inputs) => inputs.map((i) => i.value))).slice(0, readings.length);
    assert(seen.join() === readings.join(), `${when}: debía recuperar ${readings}, vi ${seen}`);
    assert(await leaving.isEnabled("#subgroup-select"), `${when}: debía poder elegir subgrupo`);
  };
  await cancelThen([1.1, 1.2, 1.3], () => visit(leaving, "Notas", "grades"));
  await leaving.click(ownPractice);
  await recovered("desde «Notas»", [1.1, 1.2, 1.3]);

  await cancelThen([2.1, 2.2, 2.3], async () => {
    await leaving.click(ownPractice);
    await leaving.waitForSelector("#measurement-fields .view-existing-btn");
  });
  await recovered("con el aviso de informe existente", [2.1, 2.2, 2.3]);
  assert((await leaving.locator(".view-existing-btn").count()) === 0, "no debía seguir ofreciendo la entrega borrada");

  const EXISTING = "**/api/submissions/existing?*";
  await cancelThen([3.1, 3.2, 3.3], async () => {
    await leaving.route(EXISTING, (route) => route.fulfill({ json: {} }));
    await leaving.click(ownPractice);
    await leaving.waitForSelector(`#measurement-fields[data-practice-id="${own.id}"]`);
    await leaving.unroute(EXISTING);
  });
  await recovered("con el formulario vacío abierto", [3.1, 3.2, 3.3]);
  await leaving.fill("#student-comment", "Sigo escribiendo");
  await leaving.waitForFunction(() => Object.keys(localStorage).some((key) => key.startsWith("quantify-draft:") && localStorage.getItem(key).includes("Sigo escribiendo") && localStorage.getItem(key).includes("3.1")));

  step("estudiante que pasa a docente con la página abierta: sigue viendo lo que cursa");
  await makeTeacher(mate, MATE, "Compañera de curso");
  await visit(matePage, "Notas", "grades");
  await matePage.locator("#student-grades .grade-course").getByText(TAKEN_NAME).waitFor({ timeout: 10_000 });
  await visit(matePage, "Mis entregas", "submissions");
  await matePage.waitForSelector(row(report.id), { state: "attached", timeout: 10_000 });
  await matePage.evaluate(() => import("/academic.js").then((m) => m.loadAcademic()));
  assert((await matePage.locator("#practice-nav-children [data-practice-id]").count()) === practices.length, "debía seguir viendo sus prácticas");
});
