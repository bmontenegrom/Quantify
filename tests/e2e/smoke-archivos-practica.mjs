import { STUDENT, TEACHER, assert, cancelDemoSubmission, revealFolds, step, withE2E } from "./lib.mjs";

const PRACTICE = "p1-estadistica";
const NAME = "guía-p1.pdf";
const CONTENT = "%PDF-1.4\n% guía de prueba\n%%EOF\n";
const LINK = `#practice-files-box a:has-text("${NAME}")`;

await withE2E({ port: process.env.E2E_PORT ?? "8216", dbName: "quantify-archivos-practica.db" }, async ({ login }) => {
  step("docente: sube un PDF chico desde el editor de la práctica");
  const { page } = await login(TEACHER, "docente");
  page.on("dialog", (dialog) => dialog.accept());
  await page.click('.tab.teacher-only[data-view="practices"]');
  await page.click(`[data-practice-open][data-practice-id="${PRACTICE}"]`);
  await revealFolds(page, "#practice-files");
  await page.waitForSelector("#practice-files:has-text('Todavía no hay guías')");
  await page.waitForTimeout(500);
  await page.setInputFiles('#practice-file-form input[name="file"]', {
    name: NAME,
    mimeType: "application/pdf",
    buffer: Buffer.from(CONTENT),
  });
  await page.click('#practice-file-form button[type="submit"]');
  await page.waitForSelector(`#practice-files a:has-text("${NAME}")`);

  step("docente: un archivo no permitido muestra el mensaje del servidor");
  await page.setInputFiles('#practice-file-form input[name="file"]', {
    name: "script.exe",
    mimeType: "application/octet-stream",
    buffer: Buffer.from("MZ"),
  });
  await page.click('#practice-file-form button[type="submit"]');
  await page.waitForSelector('.toast[data-kind="error"]:has-text("tipo de archivo no permitido")');

  step("alumno: ve la guía en el formulario y la descarga");
  const { page: sPage } = await login(STUDENT, "estudiante");
  await cancelDemoSubmission(sPage, PRACTICE);
  await sPage.click('#practice-nav-children .nav-child:has-text("Tratamiento estad")');
  await sPage.waitForSelector(LINK);
  const href = await sPage.getAttribute(LINK, "href");
  const [download] = await Promise.all([sPage.waitForEvent("download"), sPage.click(LINK)]);
  assert(download.suggestedFilename() === NAME, `el nombre descargado debía ser ${NAME} (vi ${download.suggestedFilename()})`);
  const chunks = [];
  for await (const chunk of await download.createReadStream()) chunks.push(chunk);
  const downloaded = Buffer.concat(chunks).toString();
  assert(downloaded === CONTENT, `el contenido descargado no coincide: ${JSON.stringify(downloaded)}`);

  step("docente: borra la guía y el alumno ya no la ve");
  await page.click("#practice-files [data-file-delete]");
  await page.waitForSelector("#practice-files:has-text('Todavía no hay guías')");
  await sPage.click(LINK);
  await sPage.waitForSelector('.toast[data-kind="error"]:has-text("archivo no encontrado")');
  await sPage.reload();
  await sPage.waitForSelector("#app-shell:not(.hidden)");
  await sPage.click('#practice-nav-children .nav-child:has-text("Tratamiento estad")');
  await sPage.waitForSelector(".measurement-row");
  await sPage.waitForTimeout(500);
  assert((await sPage.locator("#practice-files-box a").count()) === 0, "el alumno no debía ver guías después del borrado");
  const status = await sPage.evaluate(async (url) => (await fetch(url)).status, href);
  assert(status === 404, `la descarga de una guía borrada debía dar 404 (dio ${status})`);
});
