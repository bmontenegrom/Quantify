import { ADMIN, TEACHER, apiPost, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8193";
const SEEDED = '[data-course-open][data-course-id="fisica-experimental-i-2026"]';
const visible = (page, selector) => page.locator(selector).first().isVisible();
const staffChip = (page) => page.locator("#course-workspace tr:has([data-remove-staff]) .chip").textContent();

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
  const remove = "[data-remove-staff]";
  await page.waitForSelector(remove);
  assert((await staffChip(page)) === "Administra el curso", "el docente debía administrar el curso");

  step("admin: lo quita y lo vuelve a agregar como administrador");
  await page.click(remove);
  await page.waitForSelector(remove, { state: "detached" });
  await page.check('#course-staff-form input[name="manager"]');
  await page.click('#course-staff-form button[type="submit"]');
  await page.waitForSelector(remove);

  step("admin: crea un curso y suma al docente como docente común");
  await page.click("#course-workspace-back");
  await page.click(".add-panel summary:visible");
  await page.fill('#course-create-form input[name="name"]', "Curso nuevo");
  await page.fill('#course-create-form input[name="term"]', "2027");
  await page.click('#course-create-form button[type="submit"]');
  await page.waitForSelector("#course-staff-form");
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
  await page.selectOption('#course-staff-form select[name="user_id"]', created.id);
  await page.click('#course-staff-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelectorAll("[data-remove-staff]").length === 2);

  step("docente: administra el curso sembrado y es común en el nuevo");
  const { page: teacherPage } = await login(TEACHER, "docente");
  assert(await visible(teacherPage, '.tab[data-view="users"]'), "quien administra un curso debía ver Usuarios");
  await teacherPage.click('.tab[data-view="users"]');
  await teacherPage.waitForSelector('[data-user-action="reset"]', { state: "attached" });
  assert(!(await visible(teacherPage, '[data-user-action="reset"]')), "el reset de clave es solo del admin");
  await openCourse(teacherPage, SEEDED);
  assert(await visible(teacherPage, "#course-profile-form"), "debía editar el curso que administra");
  await openCourse(teacherPage, '[data-course-open]:not([data-course-id="fisica-experimental-i-2026"])');
  assert(!(await visible(teacherPage, "#course-profile-form")), "no debía editar el curso donde es docente común");
  assert(!(await visible(teacherPage, "#course-staff-form")), "no debía asignar personal donde es docente común");

  step("docente común: no ve la administración, sí el curso y sus grupos");
  const { page: helperPage } = await login(helper, "ayudante");
  for (const view of ["users", "practices", "instruments"]) {
    assert(!(await visible(helperPage, `.tab[data-view="${view}"]`)), `el docente común no debía ver ${view}`);
  }
  await openCourse(helperPage, SEEDED);
  assert(!(await visible(helperPage, "#course-profile-form")), "el docente común no edita el curso");
  assert(!(await visible(helperPage, "#course-practice-form")), "el docente común no habilita prácticas");
  assert(!(await visible(helperPage, "#course-staff-form")), "el docente común no asigna personal");
  await helperPage.click('.tab[data-view="gradebook"]:visible');
  assert(!(await visible(helperPage, "#grade-component-form")), "el docente común no crea componentes de nota");
});
