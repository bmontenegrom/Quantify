import { ADMIN, TEACHER, apiPost, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8193";
const SEEDED = '[data-course-open][data-course-id="fisica-experimental-i-2026"]';

await withE2E({ port: PORT, dbName: "quantify-course-staff.db" }, async ({ login }) => {
  step("admin: abre el curso y ve al docente en el personal");
  const { page } = await login(ADMIN, "admin");
  await page.click('.tab[data-view="courses"]:visible');
  await page.click("[data-course-open]");
  const remove = "[data-remove-staff]";
  await page.waitForSelector(remove);

  step("admin: quita al docente del personal");
  await page.click(remove);
  await page.waitForSelector(remove, { state: "detached" });
  const options = await page.$$eval('#course-staff-form option', (o) => o.map((x) => x.textContent));
  assert(options.some((t) => t.includes("Docente de prueba")), `el docente debía volver al selector (vi: ${options})`);

  step("admin: lo vuelve a agregar");
  await page.click('#course-staff-form button[type="submit"]');
  await page.waitForSelector(remove);

  step("admin: crea un curso nuevo desde la UI");
  await page.click("#course-workspace-back");
  await page.click(".add-panel summary:visible");
  await page.fill('#course-create-form input[name="name"]', "Curso nuevo");
  await page.fill('#course-create-form input[name="term"]', "2027");
  await page.click('#course-create-form button[type="submit"]');
  await page.waitForSelector("#course-staff-form");
  assert((await page.locator("#course-workspace").textContent()).includes("Curso nuevo"), "debía abrirse la ficha del curso nuevo");
  assert(!(await page.locator("[data-remove-staff]").count()), "el curso nuevo no debía tener personal");

  step("admin: crea un docente común y lo suma al personal");
  const helper = { email: "ayudante@quantify.local", password: "clave-segura" };
  const created = await apiPost(page, "/api/users", { ...helper, display_name: "Ayudante", role: "docente" });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(SEEDED);
  await page.selectOption('#course-staff-form select[name="user_id"]', created.id);
  await page.click('#course-staff-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelectorAll("[data-remove-staff]").length === 2);

  step("docente administrador: ve Usuarios sin reset de clave");
  const { page: teacherPage } = await login(TEACHER, "docente");
  const visible = (p, selector) => p.locator(selector).first().isVisible();
  assert(await visible(teacherPage, '.tab[data-view="users"]'), "el docente administrador debía ver Usuarios");
  await teacherPage.click('.tab[data-view="users"]');
  await teacherPage.waitForSelector('[data-user-action="reset"]', { state: "attached" });
  assert(!(await visible(teacherPage, '[data-user-action="reset"]')), "el reset de clave es solo del admin");

  step("docente común: no ve la administración, sí el curso y sus grupos");
  const { page: helperPage } = await login(helper, "ayudante");
  for (const view of ["users", "practices", "instruments"]) {
    assert(!(await visible(helperPage, `.tab[data-view="${view}"]`)), `el docente común no debía ver ${view}`);
  }
  await helperPage.click('.tab[data-view="courses"]:visible');
  await helperPage.click("[data-course-open]");
  await helperPage.waitForSelector("#course-profile-form", { state: "attached" });
  assert(!(await visible(helperPage, "#course-profile-form")), "el docente común no edita el curso");
  assert(!(await visible(helperPage, "#course-practice-form")), "el docente común no habilita prácticas");
  assert(!(await visible(helperPage, "#course-staff-form")), "el docente común no asigna personal");
  await helperPage.click('.tab[data-view="gradebook"]:visible');
  assert(!(await visible(helperPage, "#grade-component-form")), "el docente común no crea componentes de nota");
});
