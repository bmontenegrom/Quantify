import { TEACHER, assert, revealFolds, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";

await withE2E({ port: process.env.E2E_PORT ?? "8206", dbName: "quantify-archivar-curso.db" }, async ({ login }) => {
  step("docente: archiva el curso desde Datos del curso");
  const { page } = await login(TEACHER, "docente");
  page.on("dialog", (dialog) => dialog.accept());
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(`[data-course-open][data-course-id="${COURSE}"]`);
  await revealFolds(page, "#course-group-form");
  await revealFolds(page, "#course-import-form");
  await page.click("#course-archive-toggle");
  await page.waitForFunction(() => document.querySelector("#course-archive-toggle")?.textContent === "Reactivar curso");
  assert(!(await page.locator("#course-group-form").isVisible()), "el curso archivado no debía ofrecer Nuevo grupo");
  assert(!(await page.locator("#course-import-form").isVisible()), "el curso archivado no debía ofrecer importar inscriptos");

  step("docente: el curso sale de la lista y vuelve con Mostrar archivados");
  await page.click("#course-workspace-back");
  const row = `[data-course-open][data-course-id="${COURSE}"]`;
  assert(!(await page.locator(row).count()), "el curso archivado no debía estar en la lista");
  await page.check("#course-show-archived");
  await page.waitForSelector(row);
  const label = await page.locator(`tr:has(${row})`).textContent();
  assert(label.includes("Archivado"), `la fila debía decir Archivado (vi: ${label})`);

  step("docente: lo reactiva");
  await page.click(row);
  await page.click("#course-archive-toggle");
  await page.waitForFunction(() => document.querySelector("#course-archive-toggle")?.textContent === "Archivar curso");
});
