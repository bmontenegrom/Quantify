import { join } from "node:path";
import { ADMIN, ROOT, TEACHER, assert, revealFolds, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8203";
const SEEDED = '[data-course-open][data-course-id="fisica-experimental-i-2026"]';
const FIXTURE = join(ROOT, "tests", "fixtures", "inscriptos.ods");

await withE2E({ port: PORT, dbName: "quantify-importar-ods.db" }, async ({ browser, base, session, login }) => {
  step("docente: vista previa del ODS de bedelía");
  const { page } = await login(TEACHER, "docente");
  await page.click('.tab[data-view="students"]:visible');
  await page.waitForSelector('#student-directory :text("Puntos acumulados")');
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(SEEDED);
  await revealFolds(page, "#course-import-form");
  await page.setInputFiles('#course-import-form input[name="file"]', FIXTURE);
  await page.click('#course-import-form button[type="submit"]');
  await page.waitForSelector("#course-import-confirm");
  const preview = await page.locator("#course-import-report").textContent();
  assert(preview.includes("Cuenta nueva: 7"), `debían ser 7 cuentas nuevas: ${preview}`);
  assert(preview.includes("puede ser la cuenta sin cédula de Estudiante de prueba"), "debía avisar la cuenta sembrada sin cédula");
  assert(preview.includes("Grupos a crear: G1, G2, GX"), "debía avisar los grupos a crear");

  step("docente: confirma y quedan los grupos");
  await page.click("#course-import-confirm");
  await page.waitForFunction(() => document.querySelector("#course-import-report")?.textContent.includes("Importación hecha."));
  const groups = await page.locator("#course-workspace").textContent();
  for (const group of ["G1", "G2", "GX"]) assert(groups.includes(group), `faltaba el grupo ${group}`);
  assert(groups.includes("Pérez González, María"), "el nombre debía quedar en formato título");

  step("docente: los importados ya tienen sus puntos en la ficha del grupo");
  await page.locator('#course-workspace tr:has(strong:text-is("G1")) [data-group-open]').click();
  await page.waitForSelector("#group-members [data-student-open]");
  const members = await page.locator("#group-members").innerText();
  assert(members.includes("Puntos acumulados") && !members.includes("Sin notas cargadas"), `los importados debían tener sus puntos, vi ${members}`);
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(SEEDED);
  await revealFolds(page, "#course-import-form");

  step("admin: carga la cédula de la cuenta sembrada que quedó como aviso");
  const { page: admin } = await login(ADMIN, "admin");
  await admin.click('.tab[data-view="students"]:visible');
  await admin.click('tr:has-text("Estudiante de prueba") [data-student-open]');
  await admin.waitForLoadState("networkidle");
  await admin.fill('#student-profile-form input[name="document"]', "6.789.012-3");
  const saved = admin.waitForResponse((r) => r.url().includes("/api/users/") && r.request().method() === "POST");
  await admin.click('#student-profile-form button[type="submit"]');
  const response = await saved;
  assert(response.ok(), `no se pudo guardar la cédula: ${response.status()}`);
  assert(response.request().postData().includes("6.789.012-3"), "el formulario debía mandar la cédula");
  await admin.waitForFunction(
    () => document.querySelector('#student-profile-form input[name="document"]')?.value === "67890123",
  );

  step("docente: al reimportar, se reconoce esa cuenta por la cédula");
  await page.setInputFiles('#course-import-form input[name="file"]', FIXTURE);
  await page.click('#course-import-form button[type="submit"]');
  await page.waitForSelector("#course-import-confirm");
  const row = await page.locator('#course-import-report tr:has-text("Estudiante, De Prueba")').textContent();
  assert(row.includes("ya está en el grupo Grupo 1"), `debía reconocer la cuenta sembrada por su cédula: ${row}`);
  assert(!row.includes("sin cédula"), "ya no debía avisar una cuenta sin cédula");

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
  await student.click("#first-login-logout");
  await student.waitForSelector("#login-form:not(.hidden)");
  assert(await student.locator("#first-login-form.hidden").count(), "al salir debía volver al login");
  await student.fill('#login-form input[name="email"]', "1.234.567-8");
  await student.fill('#login-form input[name="password"]', "12345678");
  await student.click('#login-form button[type="submit"]');
  await student.waitForSelector("#first-login-form:not(.hidden)");
  await student.fill('#first-login-form input[name="email"]', "maria@quantify.local");
  await student.fill('#first-login-form input[name="new_password"]', "clave-nueva-1");
  await student.fill('#first-login-form input[name="repeat"]', "clave-nueva-1");
  await student.click('#first-login-form button[type="submit"]');
  await student.waitForSelector("#app-shell:not(.hidden)");
  const user = await student.locator("#session-user").textContent();
  assert(user.includes("Pérez González, María"), `debía entrar como la alumna importada: ${user}`);
});
