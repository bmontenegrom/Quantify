import { join } from "node:path";
import { ROOT, TEACHER, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8203";
const SEEDED = '[data-course-open][data-course-id="fisica-experimental-i-2026"]';
const FIXTURE = join(ROOT, "tests", "fixtures", "inscriptos.ods");

await withE2E({ port: PORT, dbName: "quantify-importar-ods.db" }, async ({ browser, base, session, login }) => {
  step("docente: vista previa del ODS de bedelía");
  const { page } = await login(TEACHER, "docente");
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(SEEDED);
  await page.setInputFiles('#course-import-form input[name="file"]', FIXTURE);
  await page.click('#course-import-form button[type="submit"]');
  await page.waitForSelector("#course-import-confirm");
  const preview = await page.locator("#course-import-report").textContent();
  assert(preview.includes("Cuenta nueva: 4"), `debían ser 4 cuentas nuevas: ${preview}`);
  assert(preview.includes("puede ser la cuenta sin cédula de Estudiante de prueba"), "debía avisar la cuenta sembrada sin cédula");
  assert(preview.includes("Grupos a crear: G1, G2, GX"), "debía avisar los grupos a crear");

  step("docente: confirma y quedan los grupos");
  await page.click("#course-import-confirm");
  await page.waitForFunction(() => document.querySelector("#course-import-report")?.textContent.includes("Importación hecha."));
  const groups = await page.locator("#course-workspace").textContent();
  for (const group of ["G1", "G2", "GX"]) assert(groups.includes(group), `faltaba el grupo ${group}`);
  assert(groups.includes("Pérez González, María"), "el nombre debía quedar en formato título");

  step("alumna importada: entra con la cédula y elige clave y email");
  const context = await browser.newContext();
  const student = await context.newPage();
  session.pages.push(student);
  student.on("pageerror", (error) => session.pageErrors.push(`alumna: ${error.message}`));
  await student.goto(base);
  await student.fill('#login-form input[name="email"]', "1.234.567-8");
  await student.fill('#login-form input[name="password"]', "12345678");
  await student.click('#login-form button[type="submit"]');
  await student.waitForSelector("#first-login-form:not(.hidden)");
  assert(await student.locator("#app-shell.hidden").count(), "la app no debía abrirse antes del primer ingreso");
  await student.fill('#first-login-form input[name="email"]', "maria@quantify.local");
  await student.fill('#first-login-form input[name="new_password"]', "clave-nueva-1");
  await student.fill('#first-login-form input[name="repeat"]', "clave-nueva-1");
  await student.click('#first-login-form button[type="submit"]');
  await student.waitForSelector("#app-shell:not(.hidden)");
  const user = await student.locator("#session-user").textContent();
  assert(user.includes("Pérez González, María"), `debía entrar como la alumna importada: ${user}`);
});
