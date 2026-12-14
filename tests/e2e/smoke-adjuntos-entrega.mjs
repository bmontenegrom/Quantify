import { STUDENT, TEACHER, assert, cancelDemoSubmission, step, withE2E } from "./lib.mjs";

const PRACTICE = "p3-relajacion";
const NAME = "informe-p3.pdf";
const CONTENT = "%PDF-1.4\n% informe de prueba\n%%EOF\n";
const BOX = "#submission-detail-body .submission-files-box";

await withE2E({ port: process.env.E2E_PORT ?? "8217", dbName: "quantify-adjuntos-entrega.db" }, async ({ login }) => {
  step("alumno: entrega P3");
  const { page: sPage } = await login(STUDENT, "estudiante");
  const acceptDialog = (dialog) => dialog.accept();
  sPage.on("dialog", acceptDialog);
  await cancelDemoSubmission(sPage, PRACTICE);
  await sPage.click('#practice-nav-children .nav-child:has-text("Relajacion Exponencial")');
  await sPage.waitForSelector(".series-table", { state: "attached" });
  await sPage.selectOption("#subgroup-select", "1");
  const idBySym = await sPage.evaluate(async (id) => {
    const def = await (await fetch(`/api/practices/${id}/definition`)).json();
    return Object.fromEntries(def.quantities.map((q) => [q.symbol, q.id]));
  }, PRACTICE);
  const tabs = sPage.locator("#practice-part-tabs .part-tab");
  await tabs.nth(1).waitFor();
  await tabs.nth(0).click();
  for (const [sym, val] of Object.entries({ R: 9980, C: 4.71e-5, T_oc: 0.5, tmedio: 0.33 })) {
    await sPage.locator(`.measurement-row[data-quantity-id="${idBySym[sym]}"] .measure-value`).first().fill(String(val));
  }
  const rint = sPage.locator(`.measurement-row--given[data-quantity-id="${idBySym.Rint}"]`);
  await rint.locator(".measure-given-value").fill("50");
  await rint.locator(".measure-given-u").fill("1");
  await tabs.nth(1).click();
  const rows = sPage.locator(".series-table tbody .series-row");
  const points = [{ f: 50, a: 4, b: 1.21 }, { f: 100, a: 4, b: 2.113 }, { f: 200, a: 4, b: 3.136 }];
  for (let i = 0; i < points.length; i++) {
    for (const [sym, val] of Object.entries(points[i])) {
      await rows.nth(i).locator(`.series-value[data-quantity-id="${idBySym[sym]}"]`).fill(String(val));
    }
  }
  const [response] = await Promise.all([
    sPage.waitForResponse((r) => r.url().endsWith("/api/submissions/form") && r.request().method() === "POST"),
    sPage.click("#submit-button"),
  ]);
  const { id: submissionId } = await response.json();
  await sPage.waitForSelector('#submit-status:has-text("Entrega guardada")', { timeout: 15_000 });

  step("alumno: abre la entrega y adjunta un PDF chico");
  await sPage.click('.tab.student-only[data-view="submissions"]');
  await sPage.click(`.submission-item[data-id="${submissionId}"]`);
  await sPage.waitForSelector(`${BOX}:has-text("0 de 10")`);
  await sPage.setInputFiles(`${BOX} input[name="file"]`, { name: NAME, mimeType: "application/pdf", buffer: Buffer.from(CONTENT) });
  await sPage.click(`${BOX} button[type="submit"]`);
  await sPage.waitForSelector(`${BOX} a:has-text("${NAME}")`);
  await sPage.waitForSelector(`${BOX}:has-text("1 de 10")`);

  step("alumno: un archivo no permitido muestra el mensaje del servidor");
  await sPage.setInputFiles(`${BOX} input[name="file"]`, { name: "script.exe", mimeType: "application/octet-stream", buffer: Buffer.from("MZ") });
  await sPage.click(`${BOX} button[type="submit"]`);
  await sPage.waitForSelector('.toast[data-kind="error"]:has-text("tipo de archivo no permitido")');
  await sPage.waitForSelector(`${BOX}:not([aria-busy])`);

  step("alumno: sube otro adjunto y lo borra");
  await sPage.setInputFiles(`${BOX} input[name="file"]`, { name: "extra.txt", mimeType: "text/plain", buffer: Buffer.from("x") });
  await sPage.click(`${BOX} button[type="submit"]`);
  await sPage.waitForSelector(`${BOX}:has-text("2 de 10")`);
  await sPage.click(`${BOX} li:has-text("extra.txt") [data-file-delete]`);
  await sPage.waitForSelector(`${BOX}:has-text("1 de 10")`);
  assert((await sPage.locator(`${BOX} a:has-text("extra.txt")`).count()) === 0, "el adjunto borrado no debía seguir en la lista");

  step("alumno: al cancelar la entrega el aviso dice que se borran sus adjuntos; lo descarta");
  sPage.off("dialog", acceptDialog);
  const [warning] = await Promise.all([
    sPage.waitForEvent("dialog").then(async (dialog) => { const text = dialog.message(); await dialog.dismiss(); return text; }),
    sPage.click("#submission-detail-body .cancel-submission-btn"),
  ]);
  sPage.on("dialog", acceptDialog);
  assert(warning.includes("Se borran también el adjunto de la entrega (incluidos los que subieron otros integrantes)"), `aviso inesperado: ${warning}`);
  await sPage.waitForSelector(`${BOX} a:has-text("${NAME}")`);

  step("alumno: si falla recargar la lista, el panel conserva la lista sin subir ni borrar y avisa en el toast");
  const listUrl = `**/api/submissions/${submissionId}/files`;
  await sPage.route(listUrl, (route) => (route.request().method() === "GET"
    ? route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ error: "falla simulada" }) })
    : route.continue()));
  await sPage.setInputFiles(`${BOX} input[name="file"]`, { name: "otro.exe", mimeType: "application/octet-stream", buffer: Buffer.from("MZ") });
  await sPage.click(`${BOX} button[type="submit"]`);
  await sPage.waitForSelector('.toast[data-kind="error"]:has-text("No se pudieron cargar los adjuntos")');
  await sPage.waitForSelector(`${BOX}:not([aria-busy])`);
  await sPage.unroute(listUrl);
  assert((await sPage.locator(`${BOX} a:has-text("${NAME}")`).count()) === 1, "la lista anterior debía seguir visible");
  assert((await sPage.locator(`${BOX} form, ${BOX} [data-file-delete]`).count()) === 0, "tras el fallo no debían quedar subir ni borrar");
  await sPage.click("#submission-workspace-back");
  await sPage.click(`.submission-item[data-id="${submissionId}"]`);
  await sPage.waitForSelector(`${BOX} input[name="file"]`);

  step("alumno: sale y vuelve a la entrega con una subida en curso; al terminar se refresca el panel visible");
  let release;
  const gate = new Promise((resolve) => { release = resolve; });
  const filesUrl = `**/api/submissions/${submissionId}/files`;
  await sPage.route(filesUrl, async (route) => {
    if (route.request().method() === "POST") await gate;
    await route.continue();
  });
  await sPage.setInputFiles(`${BOX} input[name="file"]`, { name: "lento.txt", mimeType: "text/plain", buffer: Buffer.from("y") });
  const uploaded = sPage.waitForResponse((r) => r.url().endsWith(`/api/submissions/${submissionId}/files`) && r.request().method() === "POST");
  await sPage.click(`${BOX} button[type="submit"]`);
  await sPage.click("#submission-workspace-back");
  await sPage.click(`.submission-item[data-id="${submissionId}"]`);
  await sPage.waitForSelector(`${BOX}:has-text("1 de 10")`);
  assert(await sPage.isDisabled(`${BOX} button[type="submit"]`), "con la subida en curso, Subir debía estar deshabilitado");
  release();
  await uploaded;
  await sPage.waitForSelector(`${BOX} a:has-text("lento.txt")`);
  await sPage.waitForSelector(`${BOX} button[type="submit"]:not([disabled])`);
  await sPage.unroute(filesUrl);

  step("docente: ve el adjunto en la revisión, solo para descargar, y lo descarga");
  const { page: tPage } = await login(TEACHER, "docente");
  await tPage.click('.tab.teacher-only[data-view="submissions"]');
  await tPage.click(`.submission-item[data-id="${submissionId}"]`);
  await tPage.waitForSelector(".review-form");
  const link = `${BOX} a:has-text("${NAME}")`;
  await tPage.waitForSelector(link);
  assert((await tPage.locator(`${BOX} form, ${BOX} [data-file-delete]`).count()) === 0, "el docente no debía ver subir ni borrar");
  const [download] = await Promise.all([tPage.waitForEvent("download"), tPage.click(link)]);
  assert(download.suggestedFilename() === NAME, `el nombre descargado debía ser ${NAME} (vi ${download.suggestedFilename()})`);
  const chunks = [];
  for await (const chunk of await download.createReadStream()) chunks.push(chunk);
  assert(Buffer.concat(chunks).toString() === CONTENT, "el contenido descargado no coincide");

  step("docente: revisa la entrega");
  await tPage.selectOption('.review-form [name="status"]', "aprobada");
  await Promise.all([
    tPage.waitForResponse((r) => /\/review$/.test(r.url()) && r.request().method() === "POST"),
    tPage.click('.review-form button[type="submit"]'),
  ]);

  step("alumno: con el panel abierto intenta subir tras la revisión; aunque falle recargar la lista, desaparecen los controles");
  await sPage.locator('.toast[data-kind="error"]').evaluateAll((els) => els.forEach((el) => el.remove()));
  await sPage.route(listUrl, (route) => (route.request().method() === "GET"
    ? route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ error: "falla simulada" }) })
    : route.continue()));
  await sPage.setInputFiles(`${BOX} input[name="file"]`, { name: "tarde.txt", mimeType: "text/plain", buffer: Buffer.from("z") });
  await sPage.click(`${BOX} button[type="submit"]`);
  await sPage.waitForSelector('.toast[data-kind="error"]:has-text("No se pudieron cargar los adjuntos")');
  await sPage.waitForSelector(`${BOX} form`, { state: "detached" });
  await sPage.unroute(listUrl);
  assert((await sPage.locator(`${BOX} [data-file-delete]`).count()) === 0, "tras el rechazo no debía quedar Borrar");
  assert((await sPage.locator(`${BOX} a:has-text("${NAME}")`).count()) === 1, "el adjunto debía seguir listado para descargar");

  step("alumno: ya no ve subir ni borrar, pero sigue descargando");
  await sPage.reload();
  await sPage.waitForSelector("#app-shell:not(.hidden)");
  await sPage.click('.tab.student-only[data-view="submissions"]');
  await sPage.click(`.submission-item[data-id="${submissionId}"]`);
  await sPage.waitForSelector(`${BOX} a:has-text("${NAME}")`);
  assert((await sPage.locator(`${BOX} form, ${BOX} [data-file-delete]`).count()) === 0, "con la entrega revisada no debía verse subir ni borrar");
  const [again] = await Promise.all([sPage.waitForEvent("download"), sPage.click(`${BOX} a:has-text("${NAME}")`)]);
  assert(again.suggestedFilename() === NAME, "el alumno debía poder descargar su adjunto después de la revisión");

  step("alumno: una entrega CSV no acepta adjuntos, igual que no se edita");
  await cancelDemoSubmission(sPage, "p1-estadistica");
  const rejected = await sPage.evaluate(async () => {
    const me = await (await fetch("/api/auth/me")).json();
    const form = new FormData();
    form.append("course_id", "fisica-experimental-i-2026");
    form.append("group_id", "fisica-exp-i-grupo-1");
    form.append("practice_id", "p1-estadistica");
    form.append("csv_text", "x,y\n1,2\n2,4\n3,6\n");
    const r = await fetch("/api/submissions", { method: "POST", headers: { "x-csrf-token": me.csrf_token }, body: form });
    if (!r.ok) throw new Error(`no se pudo crear la entrega CSV: ${await r.text()}`);
    const { id } = await r.json();
    const upload = new FormData();
    upload.append("file", new Blob(["x"]), "informe.pdf");
    const u = await fetch(`/api/submissions/${id}/files`, { method: "POST", headers: { "x-csrf-token": me.csrf_token }, body: upload });
    return { id, status: u.status, error: (await u.json()).error };
  });
  assert(rejected.status === 400 && rejected.error === "Las entregas por CSV no se pueden modificar.", `respuesta inesperada: ${JSON.stringify(rejected)}`);
  await sPage.reload();
  await sPage.waitForSelector("#app-shell:not(.hidden)");
  await sPage.click('.tab.student-only[data-view="submissions"]');
  await sPage.click(`.submission-item[data-id="${rejected.id}"]`);
  await sPage.waitForSelector('#submission-detail-body:has-text("todavía no habilitó")');
  assert((await sPage.locator(`${BOX} form`).count()) === 0, "la entrega CSV no debía mostrar el formulario de subida");
});
