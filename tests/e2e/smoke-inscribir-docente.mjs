import { join } from "node:path";
import { ADMIN, ROOT, TEACHER, apiPost, askedFrom, assert, coursesLoaded, holdRoute, revealFolds, step, withE2E } from "./lib.mjs";

const TAUGHT = "fisica-experimental-i-2026";
const PASSWORD = "clave-segura";
const COURSE_NAME = "Curso con prácticas";
const SECOND_NAME = "Segundo curso";
const IMPORTED_NAME = "Curso importado";
const LAST_NAME = "Curso con la práctica abierta";
const FIXTURE = join(ROOT, "tests", "fixtures", "inscriptos.ods");
const READING = "#measurement-fields input[type=number], #measurement-fields input[type=text]";
const MEMBERS = /\/api\/academic\/courses\/[^/]+\/members$/;

const readJson = (page, url) => page.evaluate(async (u) => (await fetch(u)).json(), url);

const visit = async (page, tab, view) => {
  await page.click(`.tab:text-is("${tab}"):visible`);
  await page.waitForSelector(`#${view}-view.active`);
};
const visitRedrawn = async (page, selector) => {
  const old = await page.$(selector);
  await visit(page, "Prácticas", "practices");
  await page.waitForFunction((el) => !el.isConnected, old);
};
const openRecord = async (page, id) => {
  await visit(page, "Estudiantes", "students");
  await page.click(`#student-directory [data-student-open][data-student-id="${id}"]`);
  await page.waitForSelector("#student-course-form", { state: "attached" });
};
const COURSE_SELECT = '#student-course-form [name="course_id"]';
const ENROLL = '#student-course-form button[type="submit"]';
const offered = (page) => page.locator(`${COURSE_SELECT} option`).evaluateAll((options) => options.map((option) => option.value));
const enrollMessage = (page, text) => page.locator("#student-group-form .submission-meta").getByText(text).waitFor({ timeout: 10_000 });
const practiceRow = (page, name) => page.locator(`#practice-catalog tbody tr:has(strong:text-is("${name}"))`);
const buttonsOf = async (page, name) => {
  await practiceRow(page, name).waitFor();
  return (await practiceRow(page, name).locator("button").allTextContents()).join();
};
const sideTitles = (page) => page.locator(".nav-side-title:visible").allTextContents().then((titles) => titles.join());

function dialogs(page) {
  const asked = [];
  const answers = { accept: true, asked };
  page.on("dialog", (dialog) => {
    asked.push(dialog.message());
    return answers.accept ? dialog.accept() : dialog.dismiss();
  });
  return answers;
}

await withE2E({ port: process.env.E2E_PORT ?? "8244", dbName: "quantify-inscribir-docente.db" }, async ({ login }) => {
  step("admin: prepara los cursos, las prácticas y las cuentas docentes");
  const { page: admin } = await login(ADMIN, "admin");
  const context = await readJson(admin, "/api/academic/context");
  const taught = context.courses.find((c) => c.id === TAUGHT);
  const institute = taught.institute_id;
  const teacher = context.teachers.find((t) => t.email === TEACHER.email);
  const post = (url, body) => apiPost(admin, url, body);
  const newCourse = (name, institute_id = institute) => post("/api/academic/courses", { name, term: "2026", institute_id });
  const creds = (key) => ({ email: `${key}@quantify.local`, password: PASSWORD });
  const newTeacher = (key, display_name) => post("/api/users", { ...creds(key), display_name, role: "docente" });
  const joinInstitute = (user, manager = false, id = institute) => post(`/api/academic/institutes/${id}/staff`, { user_id: user.id, manager });
  const joinCourse = (course, user, manager = false) => post(`/api/academic/courses/${course.id}/staff`, { user_id: user.id, manager });

  const course = await newCourse(COURSE_NAME);
  const second = await newCourse(SECOND_NAME);
  const imported = await newCourse(IMPORTED_NAME);
  const last = await newCourse(LAST_NAME);
  await joinCourse(course, teacher, true);
  const newbie = await newTeacher("recien", "Recién Llega");
  const late = await newTeacher("tarde", "Llega Tarde");
  const boss = await newTeacher("jefatura", "Jefatura Uno");
  const otherBoss = await newTeacher("jefatura2", "Jefatura Dos");
  for (const user of [newbie, late]) await joinInstitute(user);
  for (const user of [boss, otherBoss]) await joinInstitute(user, true);
  await joinCourse(taught, newbie);
  const elsewhere = await post("/api/academic/institutes", { name: "Otra cátedra" });
  const foreign = await newCourse("Curso de otra cátedra", elsewhere.id);
  await joinInstitute(newbie, false, elsewhere.id);
  await joinCourse(foreign, newbie, true);
  const newPractice = async (name, where) => {
    const { id } = await post(`/api/practices?institute_id=${institute}`, { name, analysis_kind: "estadistico" });
    await post(`/api/practices/${id}/quantities`, { symbol: "x", name: "Largo", unit: "m", repeated: true, quantity: "longitud" });
    await post(`/api/practices/${id}/results`, { symbol: "y", name: "Doble", unit: "m", formula: "2*x", is_final: true });
    await post(`/api/practices/${id}/status`, { status: "publicada" });
    if (where) await post(`/api/academic/courses/${where.id}/practices`, { practice_id: id });
    return { id, name };
  };
  const taken = await newPractice("Largo que se cursa", course);
  const later = await newPractice("Ancho que se cursa después", second);
  const byImport = await newPractice("Volumen que se cursa por ODS", imported);
  const free = await newPractice("Alto que nadie cursa", null);
  await post(`/api/practices/${free.id}/results`, { symbol: "w", name: "Mal declarado", unit: "s", formula: "x" });

  step("quien administra el curso: busca «docente», abre la ficha de una cuenta que no cursa nada y la inscribe");
  const { page: manager } = await login(TEACHER, "docente");
  manager.setDefaultTimeout(15_000);
  const managerDialogs = dialogs(manager);
  await coursesLoaded(manager);
  await visit(manager, "Estudiantes", "students");
  await manager.fill("#student-directory [data-table-search]", "docente");
  const found = manager.locator('#student-directory tr:has-text("Recién Llega")');
  assert((await found.textContent()).includes("Sin cursos"), "debía figurar sin cursos");
  const total = await manager.locator("#student-directory [data-table-count]").textContent();
  assert(total.endsWith(" personas"), `el total cuenta también a las cuentas docentes, vi ${total}`);
  await found.locator("[data-student-open]").click();
  await manager.waitForSelector("#student-course-form");
  assert((await offered(manager)).join() === course.id, `no debía ofrecer el curso donde ya es docente, vi ${await offered(manager)}`);
  const managerSent = [];
  manager.on("request", (request) => request.method() === "POST" && MEMBERS.test(request.url()) && managerSent.push(request.url()));
  managerDialogs.accept = false;
  await manager.click(ENROLL);
  assert(
    managerDialogs.asked.join("|") === `Recién Llega tiene una cuenta docente: mientras curse «${COURSE_NAME}» no va a poder editar las prácticas de este curso. ¿Seguimos?`,
    `debía pedir confirmación, preguntó ${managerDialogs.asked}`,
  );
  assert(managerSent.length === 0, "sin confirmar no debía mandar nada");
  assert((await manager.inputValue(COURSE_SELECT)) === course.id, "debía quedar elegido el curso");
  managerDialogs.accept = true;
  await manager.click(ENROLL);
  await enrollMessage(manager, "Estudiante inscrito");
  const panel = await manager.locator("#student-groups-panel").textContent();
  assert(panel.includes(COURSE_NAME) && panel.includes("General"), `la ficha debía mostrar el curso y General: ${panel}`);

  step("quien administra el curso: a una cuenta de estudiante la inscribe sin preguntar");
  const pupilAccount = await post("/api/users", { ...creds("estudia"), display_name: "Solo Estudia", role: "estudiante" });
  await manager.reload();
  await coursesLoaded(manager);
  await openRecord(manager, pupilAccount.id);
  managerDialogs.asked.length = 0;
  await manager.selectOption(COURSE_SELECT, course.id);
  await manager.click(ENROLL);
  await enrollMessage(manager, "Estudiante inscrito");
  assert(managerDialogs.asked.length === 0, `no debía preguntar, preguntó ${managerDialogs.asked}`);

  step("quien solo administra el curso: no se le ofrece inscribir a quien administra el instituto");
  await openRecord(manager, otherBoss.id);
  assert((await offered(manager)).join() === "", `no debía ofrecer ningún curso, vi ${await offered(manager)}`);

  step("quien administra el curso: si el servidor rechaza la inscripción, la ficha dice por qué y conserva el curso elegido");
  await openRecord(manager, late.id);
  const choices = await offered(manager);
  assert(choices.length === 2, `debía haber dos cursos, vi ${choices}`);
  await manager.selectOption(COURSE_SELECT, choices[1]);
  await joinCourse({ id: choices[1] }, late);
  await manager.click(ENROLL);
  await enrollMessage(manager, "Esa persona es docente de este curso: para inscribirla, primero quitala del personal.");
  assert((await manager.inputValue(COURSE_SELECT)) === choices[1], "debía quedar elegido el mismo curso");
  assert(await manager.isEnabled(ENROLL), "después del rechazo debía poder reintentar");
  await manager.route(MEMBERS, (route) => route.abort());
  await manager.click(ENROLL);
  await enrollMessage(manager, "No se pudo conectar con el servidor");
  assert(await manager.isEnabled(ENROLL), "si falla la conexión debía poder reintentar");
  await manager.unroute(MEMBERS);

  step("la cuenta docente inscripta ve las dos secciones, «La cursás» en el catálogo y entrega la práctica");
  const { page: pupil } = await login(creds("recien"), "recién llega");
  pupil.setDefaultTimeout(15_000);
  await coursesLoaded(pupil);
  assert((await sideTitles(pupil)) === "Donde enseño,Donde curso", `debía ver las dos secciones, vi ${await sideTitles(pupil)}`);
  await visit(pupil, "Prácticas", "practices");
  const plain = await practiceRow(pupil, taken.name).textContent();
  assert(plain.includes("La cursás") && plain.includes("Sin permiso de edición") && !plain.includes("Mientras"), `no debía sugerir que podría editarla: ${plain}`);
  assert((await buttonsOf(pupil, taken.name)) === "", "no debía tener botones");
  await pupil.click(`#practice-nav-children [data-practice-id="${taken.id}"]`);
  await pupil.waitForSelector(`#measurement-fields[data-practice-id="${taken.id}"]`);
  await pupil.selectOption("#subgroup-select", "1");
  await pupil.locator(READING).first().fill("1.25");
  const [answer] = await Promise.all([
    pupil.waitForResponse((r) => r.url().endsWith("/api/submissions/form")),
    pupil.click("#submit-button"),
  ]);
  assert(answer.ok(), `la entrega debía guardarse: ${await answer.text()}`);
  await pupil.waitForSelector('#submit-status:has-text("Entrega guardada")');

  step("quien administra el instituto: si no confirma su propia inscripción, no se manda nada");
  const { page: own } = await login(creds("jefatura"), "jefatura uno");
  own.setDefaultTimeout(15_000);
  const ownDialogs = dialogs(own);
  await coursesLoaded(own);
  await own.evaluate(() => (window.sameLoad = true));
  assert((await sideTitles(own)) === "", "todavía no debía ver secciones");
  await visit(own, "Prácticas", "practices");
  for (const { name } of [taken, later, free]) assert((await buttonsOf(own, name)) === "Editar,Duplicar", `${name}: debía poder editarla`);
  const sent = [];
  own.on("request", (request) => request.method() === "POST" && MEMBERS.test(request.url()) && sent.push(request.url()));
  await openRecord(own, boss.id);
  await own.selectOption(COURSE_SELECT, course.id);
  ownDialogs.accept = false;
  await own.click(ENROLL);
  const question = `Vas a cursar «${COURSE_NAME}» como estudiante: dejás de administrarlo, no vas a poder editar sus prácticas mientras el curso esté activo y otra persona tiene que darte de baja. ¿Seguimos?`;
  assert(ownDialogs.asked.join("|") === question, `debía pedir confirmación, preguntó ${ownDialogs.asked}`);
  assert(sent.length === 0, `no debía mandar nada, vi ${sent}`);
  assert((await own.inputValue(COURSE_SELECT)) === course.id, "debía quedar elegido el curso");

  step("quien administra el instituto: al confirmar, el menú, los cursos y el catálogo cambian sin recargar");
  const expectTaken = async (name) => {
    await visit(own, "Prácticas", "practices");
    await practiceRow(own, name).getByText("La cursás").waitFor();
    const text = await practiceRow(own, name).textContent();
    assert(text.includes("la edita otra persona que administre el instituto o un admin"), `debía decir quién la edita: ${text}`);
    assert((await buttonsOf(own, name)) === "", `${name}: no debía tener botones`);
    assert(await own.locator("#practice-catalog .data-table-wrap").evaluate((el) => el.scrollWidth <= el.clientWidth), "la explicación debía verse entera");
  };
  ownDialogs.accept = true;
  const CONTEXT = /\/api\/academic\/context$/;
  const reload = await holdRoute(own, CONTEXT, null, askedFrom("teach"));
  await own.click(ENROLL);
  await reload.arrived;
  assert(await own.isDisabled(ENROLL), "no debía poder inscribirse otra vez mientras se actualizan los datos");
  await reload.release();
  await enrollMessage(own, `Ahora cursás «${COURSE_NAME}»`);
  await own.unroute(CONTEXT);
  await own.locator('.nav-side-title:text-is("Donde curso")').waitFor();
  assert((await sideTitles(own)) === "Donde enseño,Donde curso", `debía ver las dos secciones, vi ${await sideTitles(own)}`);
  await own.waitForSelector(`#practice-nav-children [data-practice-id="${taken.id}"]`, { state: "attached" });
  await visit(own, "Cursos", "courses");
  const taughtIds = () => own.locator("#course-catalog [data-course-open]").evaluateAll((items) => items.map((item) => item.dataset.courseId));
  assert(!(await taughtIds()).includes(course.id) && (await taughtIds()).includes(second.id), `el curso debía salir de los que administra, vi ${await taughtIds()}`);
  await expectTaken(taken.name);
  for (const { name } of [later, free]) assert((await buttonsOf(own, name)) === "Editar,Duplicar", `${name}: debía seguir pudiendo editarla`);

  step("quien ya cursa: al inscribirse en otro curso, sus prácticas aparecen aunque se vaya al catálogo mientras tanto");
  await openRecord(own, boss.id);
  await own.selectOption(COURSE_SELECT, second.id);
  const held = await holdRoute(own, MEMBERS);
  await own.click(ENROLL);
  await held.arrived;
  await visit(own, "Prácticas", "practices");
  await held.release();
  await practiceRow(own, later.name).getByText("La cursás").waitFor();
  await own.waitForSelector(`#practice-nav-children [data-practice-id="${later.id}"]`, { state: "attached" });
  await expectTaken(later.name);
  await own.unroute(MEMBERS);

  step("quien administra el instituto: si el ODS trae su cédula, el menú también cambia sin recargar");
  await post(`/api/users/${boss.id}`, { email: creds("jefatura").email, display_name: "Jefatura Uno", role: "docente", document: "1.234.567-8" });
  await visit(own, "Cursos", "courses");
  await own.click(`#course-catalog [data-course-open][data-course-id="${imported.id}"]`);
  await revealFolds(own, "#course-import-form");
  assert((await own.locator("#course-workspace").textContent()).includes("se inscribe como estudiante"), "la ayuda debía hablar de las cuentas docentes");
  await own.setInputFiles('#course-import-form input[name="file"]', FIXTURE);
  await own.click('#course-import-form button[type="submit"]');
  await own.waitForSelector("#course-import-confirm");
  await post(`/api/users/${late.id}`, { email: creds("tarde").email, display_name: "Llega Tarde", role: "docente", document: "23456789" });
  await own.click("#course-import-confirm");
  await own.locator("#course-import-report").getByText("Cambió alguna cuenta desde la vista previa: volvé a leer el archivo con «Vista previa» antes de confirmar.").waitFor();
  await own.click('#course-import-form button[type="submit"]');
  await own.waitForSelector("#course-import-confirm");
  const preview = await own.locator("#course-import-report").textContent();
  assert(preview.includes("Pérez González, María") && preview.includes("Jefatura Uno es una cuenta docente: se inscribe como estudiante y deja de administrar este curso"), `la vista previa debía avisarlo: ${preview}`);
  assert(preview.includes("Aviso: 6") && preview.includes("Error: 1"), `la vista previa debía traer 6 avisos y 1 error: ${preview}`);
  const IMPORT = /\/import\?confirm=true$/;
  const imports = [];
  own.on("request", (request) => IMPORT.test(request.url()) && imports.push(request.url()));
  ownDialogs.asked.length = 0;
  ownDialogs.accept = false;
  await own.click("#course-import-confirm");
  await own.waitForTimeout(300);
  assert(imports.length === 0, "sin confirmar no debía mandar nada");
  assert(
    ownDialogs.asked.join("|") === `Jefatura Uno administra el instituto: mientras curse «${IMPORTED_NAME}» deja de administrar ese curso, no va a poder editar sus prácticas y otra persona tiene que darle de baja.\n\nLlega Tarde tiene una cuenta docente: mientras curse «${IMPORTED_NAME}» no va a poder editar las prácticas de este curso. ¿Seguimos?`,
    `debía pedir confirmación, preguntó ${ownDialogs.asked}`,
  );
  assert((await own.locator("#course-import-report").textContent()) === preview, "debía seguir la vista previa");
  ownDialogs.accept = true;
  const heldImport = await holdRoute(own, IMPORT);
  await own.click("#course-import-confirm");
  await heldImport.arrived;
  await visitRedrawn(own, "#new-practice-form");
  assert((await buttonsOf(own, byImport.name)) === "Editar,Duplicar", "antes de importar debía poder editarla");
  const newName = '#new-practice-form [name="name"]';
  await revealFolds(own, newName);
  await own.fill(newName, "Práctica a medio escribir");
  await heldImport.release();
  await practiceRow(own, byImport.name).getByText("La cursás").waitFor().catch(() => assert(false, "el catálogo abierto debía marcar la práctica al terminar la importación"));
  await own.unroute(IMPORT);
  assert((await buttonsOf(own, byImport.name)) === "", "no debía tener botones");
  assert((await own.inputValue(newName)) === "Práctica a medio escribir", "debía seguir lo escrito en «Nueva práctica»");
  const notice = await own.locator('.toast[data-kind="success"]:has-text("Inscriptos importados")').textContent();
  assert(notice.includes("Inscriptos importados. Quedaron 6 filas con aviso y 1 con error."), `debía decir cuántas filas quedaron sin importar, vi ${notice}`);
  await own.waitForFunction(async (id) => {
    const { sideData } = await import("/state.js");
    return sideData("take").academic?.courses.some((item) => item.id === id);
  }, imported.id);
  assert(!(await taughtIds()).includes(imported.id), "el curso importado debía salir de los que administra");

  step("con una práctica abierta, los datos que llegan no borran lo escrito");
  await own.click(`[data-practice-open][data-practice-id="${free.id}"]`);
  const openDescription = '#practice-info-form [name="description"]';
  await revealFolds(own, openDescription);
  await own.fill(openDescription, "Descripción a medio escribir");
  await own.evaluate(() => import("/academic.js").then((m) => m.refreshAcademic("")));
  assert((await own.inputValue(openDescription)) === "Descripción a medio escribir", "debía seguir lo escrito en la práctica abierta");
  assert(await own.locator(openDescription).evaluate((el) => el === document.activeElement), "debía seguir el foco");

  step("con una práctica abierta, quien se inscribe en un curso que la usa ya no puede editarla y no pierde lo escrito");
  await post(`/api/academic/courses/${last.id}/practices`, { practice_id: free.id });
  const save = '#practice-info-form button[type="submit"]';
  const archive = "#practice-workspace [data-practice-status]";
  const editable = () => own.locator('#practice-workspace :is(input, select, textarea, [type="submit"], [data-practice-status], [data-edit-quantity], [data-delete-quantity], [data-delete-result], [data-move], [data-practice-publish-version], [data-problem], [data-cancel-quantity]):enabled').count();
  assert((await own.isEnabled(save)) && (await own.isEnabled(archive)), "antes de inscribirse debía poder editarla");
  const problem = own.locator("#practice-problems li", { hasText: "el mensurando w" });
  const rowName = '[data-edit-quantity-form] [name="name"]';
  await problem.locator("[data-problem]").waitFor();
  await own.click("#practice-workspace [data-edit-quantity]");
  await own.fill(rowName, "Largo a medio escribir");
  await openRecord(own, boss.id);
  await own.selectOption(COURSE_SELECT, last.id);
  const heldLast = await holdRoute(own, MEMBERS);
  await own.click(ENROLL);
  await heldLast.arrived;
  await visit(own, "Prácticas", "practices");
  assert((await own.inputValue(openDescription)) === "Descripción a medio escribir", "debía seguir abierta con lo escrito");
  await heldLast.release();
  const lock = own.locator("#practice-taken");
  await lock.getByText("La cursás").waitFor();
  await own.unroute(MEMBERS);
  const expectLocked = async () => {
    assert((await lock.textContent()).includes("la edita otra persona que administre el instituto o un admin"), "debía decir quién la edita");
    assert((await own.inputValue(openDescription)) === "Descripción a medio escribir", "no debía perderse lo escrito");
    assert((await own.inputValue(rowName)) === "Largo a medio escribir", "no debía perderse lo escrito en la fila abierta");
    await problem.waitFor();
    assert((await problem.locator("button").count()) === 0, "el problema debía verse como texto, sin abrir un formulario");
    for (const field of [openDescription, rowName, '#practice-file-form [name="file"]', '#practice-kind-form select']) {
      assert(await own.locator(field).evaluate((el) => getComputedStyle(el).opacity === "0.5"), `${field}: debía verse deshabilitado`);
    }
    assert((await editable()) === 0, `no debía quedar nada para editar, vi ${await editable()}`);
  };
  await expectLocked();
  await visit(own, "Estudiantes", "students");
  await visitRedrawn(own, openDescription);
  await expectLocked();
  assert(await own.isEnabled("#practice-workspace-back"), "debía poder volver al listado");
  await post(`/api/academic/courses/${last.id}`, { name: LAST_NAME, term: "2026", active: false });
  await own.evaluate(() => import("/academic.js").then((m) => m.refreshAcademic("")));
  await lock.waitFor({ state: "detached" });
  assert((await own.inputValue(openDescription)) === "Descripción a medio escribir", "al archivar el curso debía seguir lo escrito");
  assert((await own.inputValue(rowName)) === "Largo a medio escribir", "al archivar el curso debía seguir lo escrito en la fila");
  await problem.locator("[data-problem]").waitFor();
  assert(await own.isEnabled("[data-cancel-quantity]"), "al archivar el curso debía poder cerrar la fila");
  await own.click(save);
  await own.locator("#practice-workspace .practice-status").waitFor();
  const stored = (await readJson(own, "/api/practices")).find((p) => p.id === free.id);
  assert(stored.description === "Descripción a medio escribir", "con el curso archivado debía poder guardarla");
  await own.click("#practice-workspace-back");
  await practiceRow(own, free.name).waitFor();
  assert(await own.evaluate(() => window.sameLoad === true), "no debía recargarse la página");

  step("otra persona que administra el instituto sigue pudiendo editar");
  const { page: open } = await login(creds("jefatura2"), "jefatura dos");
  open.setDefaultTimeout(15_000);
  await coursesLoaded(open);
  await visit(open, "Prácticas", "practices");
  for (const { name } of [taken, later]) assert((await buttonsOf(open, name)) === "Editar,Duplicar", `${name}: debía poder editarla`);

  step("con el editor abierto, la inscriben: el guardado siguiente dice por qué no y conserva lo escrito");
  await open.click(`[data-practice-open][data-practice-id="${later.id}"]`);
  const description = '#practice-info-form [name="description"]';
  await revealFolds(open, description);
  await open.fill(description, "Escrita antes de la inscripción");
  const adminDialogs = dialogs(admin);
  await admin.reload();
  await coursesLoaded(admin);
  await openRecord(admin, otherBoss.id);
  await admin.selectOption(COURSE_SELECT, second.id);
  adminDialogs.accept = false;
  await admin.click(ENROLL);
  assert(
    adminDialogs.asked.join("|") === `Jefatura Dos administra el instituto: mientras curse «${SECOND_NAME}» deja de administrar ese curso y no va a poder editar sus prácticas. ¿Seguimos?`,
    `debía pedir confirmación, preguntó ${adminDialogs.asked}`,
  );
  const membersOf = async (id) => (await readJson(admin, "/api/academic/context")).courses.find((c) => c.id === id).members.map((m) => m.id);
  assert(!(await membersOf(second.id)).includes(otherBoss.id), "sin confirmar no debía inscribir");
  assert((await admin.inputValue(COURSE_SELECT)) === second.id, "debía quedar elegido el curso");
  adminDialogs.accept = true;
  await admin.click(ENROLL);
  await enrollMessage(admin, "Estudiante inscrito");
  await open.click('#practice-info-form button[type="submit"]');
  await open.locator("#practice-workspace .practice-status").getByText("Estás cursando esta práctica: la edita otra persona que administre el instituto o un admin.").waitFor();
  assert((await open.inputValue(description)) === "Escrita antes de la inscripción", "debía quedar lo escrito");

  step("si la cuenta cambió después de cargar la página, no se inscribe y el intento siguiente pregunta lo que corresponde");
  const changing = await post("/api/users", { ...creds("cambia"), display_name: "Cambia De Rol", role: "estudiante" });
  await admin.reload();
  await coursesLoaded(admin);
  await openRecord(admin, changing.id);
  await admin.selectOption(COURSE_SELECT, second.id);
  const expectStale = async (question) => {
    adminDialogs.asked.length = 0;
    const answered = admin.waitForResponse((r) => MEMBERS.test(r.url()));
    await admin.click(ENROLL);
    assert((await answered).status() === 409, "el servidor debía rechazarla");
    await enrollMessage(admin, "La cuenta de esa persona cambió y no se inscribió. Volvé a tocar «Inscribir» para ver el aviso actualizado.");
    await admin.waitForFunction((selector) => !document.querySelector(selector).disabled, ENROLL);
    assert(adminDialogs.asked.join("|") === question, `preguntó ${adminDialogs.asked}`);
    assert(!(await membersOf(second.id)).includes(changing.id), "no debía inscribirse");
    assert((await admin.inputValue(COURSE_SELECT)) === second.id, "debía quedar elegido el curso");
  };
  await post(`/api/users/${changing.id}`, { email: creds("cambia").email, display_name: "Cambia De Rol", role: "docente" });
  await expectStale("");
  await joinInstitute(changing, true);
  await expectStale(`Cambia De Rol tiene una cuenta docente: mientras curse «${SECOND_NAME}» no va a poder editar las prácticas de este curso. ¿Seguimos?`);
  adminDialogs.asked.length = 0;
  await admin.click(ENROLL);
  await enrollMessage(admin, "Estudiante inscrito");
  assert(
    adminDialogs.asked.join("|") === `Cambia De Rol administra el instituto: mientras curse «${SECOND_NAME}» deja de administrar ese curso y no va a poder editar sus prácticas. ¿Seguimos?`,
    `debía preguntar con los datos nuevos, preguntó ${adminDialogs.asked}`,
  );
  assert((await membersOf(second.id)).includes(changing.id), "debía quedar inscripta");
});
