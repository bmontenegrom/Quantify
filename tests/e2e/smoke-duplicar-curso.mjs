import { ADMIN, TEACHER, assert, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";

await withE2E({ port: process.env.E2E_PORT ?? "8207", dbName: "quantify-duplicar-curso.db" }, async ({ login }) => {
  step("docente sin administrar el instituto: no ve Duplicar curso");
  const teacher = await login(TEACHER, "docente");
  await teacher.page.click('.tab[data-view="courses"]:visible');
  await teacher.page.click(`[data-course-open][data-course-id="${COURSE}"]`);
  await teacher.page.waitForSelector("#course-profile-form");
  assert(!(await teacher.page.locator("#course-duplicate").count()), "el docente no debía ver Duplicar curso");

  step("admin: archiva el curso y abre Duplicar");
  const { page } = await login(ADMIN, "admin");
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(`[data-course-open][data-course-id="${COURSE}"]`);
  const groups = await page.locator(".metric:has-text('Grupos') .metric-value").textContent();
  page.on("dialog", (dialog) => dialog.accept());
  await page.click("#course-archive-toggle");
  await page.waitForFunction(() => document.querySelector("#course-archive-toggle")?.textContent === "Reactivar curso");
  await page.click("#course-duplicate");
  const name = await page.inputValue('#course-duplicate-form input[name="name"]');
  assert(name.endsWith(" (copia)"), `el nombre debía venir precargado con (copia) (vi: ${name})`);

  step("admin: un error deja el formulario abierto con lo ingresado");
  await page.fill('#course-duplicate-form input[name="name"]', "   ");
  await page.fill('#course-duplicate-form input[name="term"]', "2027");
  await page.click('#course-duplicate-form button[type="submit"]');
  await page.waitForSelector('#course-profile-form .submission-meta:has-text("nombre es requerido")');
  assert(await page.locator("#course-duplicate-form").isVisible(), "el formulario debía seguir abierto tras el error");
  const kept = await page.inputValue('#course-duplicate-form input[name="term"]');
  assert(kept === "2027", `el periodo ingresado debía conservarse (vi: ${kept})`);

  step("admin: duplica el curso archivado con otro periodo");
  await page.fill('#course-duplicate-form input[name="name"]', name);
  await page.click('#course-duplicate-form button[type="submit"]');

  step("admin: abre el curso nuevo con sus grupos y sin inscriptos");
  await page.waitForFunction((title) => document.querySelector("#course-workspace h3")?.textContent === title, name);
  const term = await page.locator(".workspace-head .submission-meta").first().textContent();
  assert(term === "2027", `el curso nuevo debía tener el periodo 2027 (vi: ${term})`);
  const copyGroups = await page.locator(".metric:has-text('Grupos') .metric-value").textContent();
  assert(copyGroups === groups, `el curso nuevo debía tener ${groups} grupos (vi: ${copyGroups})`);
  const students = await page.locator(".metric:has-text('Estudiantes') .metric-value").textContent();
  assert(students === "0", `el curso nuevo no debía tener inscriptos (vi: ${students})`);
  assert(!(await page.locator(".workspace-head .chip:has-text('Archivado')").count()), "el curso nuevo debía nacer activo");

  step("admin: el curso nuevo aparece en la lista");
  await page.click("#course-workspace-back");
  await page.locator("#course-catalog tr", { hasText: name }).filter({ hasText: "2027" }).waitFor();
});
