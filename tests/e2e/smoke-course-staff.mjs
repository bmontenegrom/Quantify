import { ADMIN, TEACHER, apiPost, assert, revealFolds, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8193";
const SEEDED = '[data-course-open][data-course-id="fisica-experimental-i-2026"]';
const visible = (page, selector) => page.locator(selector).first().isVisible();
const staffChip = (page) => page.locator("#course-workspace tr:has([data-remove-staff]) .status-chip").textContent();
const coursesLoaded = (page) => page.waitForSelector("#course-catalog [data-course-open]", { state: "attached" });

async function openCourse(page, selector) {
  await page.click('.tab[data-view="courses"]:visible');
  if (await page.locator("#course-workspace-back:visible").count()) await page.click("#course-workspace-back");
  await page.click(selector);
  await page.waitForSelector("#course-workspace:not(.hidden)");
}

await withE2E({ port: PORT, dbName: "quantify-course-staff.db" }, async ({ login }) => {
  step("admin: el docente administra el curso sembrado");
  const { page } = await login(ADMIN, "admin");
  await openCourse(page, SEEDED);
  await revealFolds(page, "#course-staff-form");
  const remove = "[data-remove-staff]";
  await page.waitForSelector(remove);
  assert((await staffChip(page)) === "Administra el curso", "el docente debía administrar el curso");

  step("admin: lo quita y lo vuelve a agregar como administrador");
  await page.click(remove);
  await page.waitForSelector(remove, { state: "detached" });
  await page.check('#course-staff-form input[name="manager"]');
  await page.click('#course-staff-form button[type="submit"]');
  await page.waitForSelector(remove);

  step("admin: un error en Personal docente cerrado abre la sección");
  await page.click('[data-fold$=":staff"] > summary');
  await page.route("**/staff/remove", (route) => route.fulfill({ status: 400, contentType: "application/json", body: JSON.stringify({ error: "Error de prueba" }) }));
  await page.locator(remove).first().evaluate((button) => button.click());
  await page.waitForSelector('[data-fold$=":staff"][open] :text("Error de prueba")');
  await page.unroute("**/staff/remove");

  step("admin: crea un curso y suma al docente como docente común");
  await page.click("#course-workspace-back");
  await page.click("#course-create-panel summary");
  await page.fill('#course-create-form input[name="name"]', "Curso nuevo");
  await page.fill('#course-create-form input[name="term"]', "2027");
  await page.click('#course-create-form button[type="submit"]');
  await revealFolds(page, "#course-staff-form");
  assert(!(await page.locator(remove).count()), "el curso nuevo no debía tener personal");
  await page.click('#course-staff-form button[type="submit"]');
  await page.waitForSelector(remove);
  assert((await staffChip(page)) === "Docente", "debía quedar como docente común");

  step("admin: crea un docente común y lo suma al curso sembrado");
  const helper = { email: "ayudante@quantify.local", password: "clave-segura" };
  const created = await apiPost(page, "/api/users", { ...helper, display_name: "Ayudante", role: "docente" });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await openCourse(page, SEEDED);
  assert(
    !(await page.locator(`#course-staff-form option[value="${created.id}"]`).count()),
    "un docente que no es del instituto no se ofrece para el curso",
  );
  await page.click("#course-workspace-back");
  await page.click("#institute-panel details summary");
  await page.selectOption('#institute-panel [data-institute-add] select[name="user_id"]', created.id);
  await page.click('#institute-panel [data-institute-add] button[type="submit"]');
  await page.waitForFunction(() => document.querySelectorAll("#institute-panel [data-institute-remove]").length === 2);
  await openCourse(page, SEEDED);
  await revealFolds(page, "#course-staff-form");
  await page.selectOption('#course-staff-form select[name="user_id"]', created.id);
  await page.click('#course-staff-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelectorAll("[data-remove-staff]").length === 2);

  step("docente: administra el curso sembrado y es común en el nuevo");
  const { page: teacherPage } = await login(TEACHER, "docente");
  await coursesLoaded(teacherPage);
  assert(await visible(teacherPage, '.tab[data-view="users"]'), "quien administra un curso debía ver Usuarios");
  await teacherPage.click('.tab[data-view="users"]');
  await teacherPage.waitForSelector('[data-user-action="reset"]', { state: "attached" });
  assert(!(await visible(teacherPage, '[data-user-action="reset"]')), "el reset de clave es solo del admin");
  await openCourse(teacherPage, SEEDED);
  assert(await visible(teacherPage, "#course-profile-form"), "debía editar el curso que administra");
  await openCourse(teacherPage, '[data-course-open]:not([data-course-id="fisica-experimental-i-2026"])');
  assert(!(await visible(teacherPage, "#course-profile-form")), "no debía editar el curso donde es docente común");
  await revealFolds(teacherPage, "#course-staff-form");
  assert(!(await visible(teacherPage, "#course-staff-form")), "no debía asignar personal donde es docente común");

  step("docente común: no ve la administración, sí el curso y sus grupos");
  const { page: helperPage } = await login(helper, "ayudante");
  await coursesLoaded(helperPage);
  for (const view of ["users", "practices", "instruments"]) {
    assert(!(await visible(helperPage, `.tab[data-view="${view}"]`)), `el docente común no debía ver ${view}`);
  }
  await openCourse(helperPage, SEEDED);
  assert(!(await visible(helperPage, "#course-profile-form")), "el docente común no edita el curso");
  assert(!(await visible(helperPage, "#course-practice-form")), "el docente común no habilita prácticas");
  await revealFolds(helperPage, "#course-staff-form");
  assert(!(await visible(helperPage, "#course-staff-form")), "el docente común no asigna personal");
  await helperPage.click('.tab[data-view="gradebook"]:visible');
  await helperPage.waitForSelector("#teacher-gradebook .detail-empty, #teacher-gradebook .grade-course");
  assert(!(await visible(helperPage, "#grade-category-form")), "el docente común no edita el esquema de calificación");
  assert(
    (await helperPage.locator("#teacher-gradebook").textContent()).includes("lo arma quien administra el curso"),
    "el docente común debía ver que el esquema lo arma quien administra el curso",
  );
});

await withE2E({ port: String(Number(PORT) + 100), dbName: "quantify-institutes.db" }, async ({ login }) => {
  step("admin: crea un instituto y nombra al docente para administrarlo");
  const { page } = await login(ADMIN, "admin");
  await page.click('.tab[data-view="courses"]:visible');
  await page.fill('#institute-create-form input[name="name"]', "Química");
  await page.click('#institute-create-form button[type="submit"]');
  const chemistry = '#institute-panel details:has(summary:has-text("Química"))';
  await page.waitForSelector(chemistry);
  await page.click(`${chemistry} summary`);
  await page.check(`${chemistry} [data-institute-add] input[name="manager"]`);
  await page.click(`${chemistry} [data-institute-add] button[type="submit"]`);
  await page.waitForSelector(`${chemistry} [data-institute-manager][data-manager="true"]`);

  step("docente: crea un curso en el instituto que administra");
  const { page: teacherPage } = await login(TEACHER, "docente");
  await coursesLoaded(teacherPage);
  await teacherPage.click('.tab[data-view="courses"]:visible');
  assert(await visible(teacherPage, "#institute-panel"), "quien administra un instituto debía ver su panel");
  assert(!(await visible(teacherPage, "#institute-create-form")), "solo el admin crea institutos");
  await teacherPage.click("#course-create-panel summary");
  assert(!(await visible(teacherPage, "#course-institute-field")), "con un solo instituto no se elige");
  await teacherPage.fill('#course-create-form input[name="name"]', "Química I");
  await teacherPage.fill('#course-create-form input[name="term"]', "2027");
  await teacherPage.click('#course-create-form button[type="submit"]');
  await teacherPage.waitForSelector("#course-profile-form");
  assert((await teacherPage.locator("#course-workspace h3").first().textContent()) === "Química I", "debía abrir el curso nuevo");
  assert(
    !(await teacherPage.locator('#course-practice-form option[value="p1-partes"]').count()),
    "las prácticas de otro instituto no se ofrecen",
  );
});
