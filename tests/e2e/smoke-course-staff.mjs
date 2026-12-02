import { ADMIN, TEACHER, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8193";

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

  step("docente: ve el curso");
  const { page: teacherPage } = await login(TEACHER, "docente");
  await teacherPage.click('.tab[data-view="courses"]:visible');
  await teacherPage.waitForSelector("[data-course-open]");
});
