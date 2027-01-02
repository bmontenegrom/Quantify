import { join } from "node:path";
import { ARTIFACTS, STUDENT, TEACHER, apiPost, assert, holdRoute, step, watchAlerts, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8182";
const NAME = "Apreciación";
const ID = "apreciacion";

const getJson = (page, url) => page.evaluate(async (u) => (await fetch(u)).json(), url);

await withE2E({ port: PORT, dbName: "quantify-apreciacion.db" }, async ({ login }) => {
  step("docente: crea una práctica con una densidad y la habilita en el curso");
  const { page } = await login(TEACHER, "docente");
  const base = `/api/practices/${ID}`;
  await apiPost(page, "/api/practices", { name: NAME, analysis_kind: "estadistico" });
  const rho = await apiPost(page, `${base}/quantities`, {
    symbol: "rho",
    name: "Densidad",
    unit: "g/cm3",
    repeated: false,
    quantity: "densidad",
    input_widget: "teclado",
  });
  await apiPost(page, `${base}/results`, { symbol: "y", name: "Salida", unit: "g/cm3", formula: "rho", is_final: true });
  await apiPost(page, `${base}/status`, { status: "publicada" });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab.teacher-only[data-view="courses"]');
  await page.click("[data-course-open]");
  await page.selectOption('#course-practice-form select[name="practice_id"]', ID);
  await page.click('#course-practice-form button[type="submit"]');
  await page.waitForSelector(`[data-disable-practice][data-practice-id="${ID}"]`);

  step("estudiante: elige el densímetro y aparece la apreciación de la escala");
  const { page: sPage } = await login(STUDENT, "estudiante");
  await sPage.click(`#practice-nav-children .nav-child:has-text("${NAME}")`);
  const row = sPage.locator(`#measurement-fields .measurement-row[data-quantity-id="${rho.id}"]`);
  await row.waitFor();
  await sPage.waitForLoadState("networkidle");
  const field = row.locator(".measure-appreciation");
  assert((await field.count()) === 0, "sin escala de apreciación no debía haber campo");
  const densimetro = await row
    .locator(".measure-instrument option")
    .evaluateAll((opts) => opts.find((o) => /densimetro/i.test(o.textContent))?.value);
  assert(densimetro, "el curso debía tener el densímetro");
  await row.locator(".measure-instrument").selectOption(densimetro);
  await field.waitFor();
  assert((await field.inputValue()) === "0.001", `debía precargar la apreciación de la escala, vi "${await field.inputValue()}"`);
  await row.locator(".measure-scale").selectOption("");
  assert((await field.count()) === 0, "sin escala el campo debía desaparecer");
  await row.locator(".measure-scale").selectOption({ index: 1 });
  await field.waitFor();

  step("estudiante: lo que escribió vuelve al volver a la misma escala");
  await field.fill("0.005");
  await row.locator(".measure-instrument").selectOption("");
  assert((await field.count()) === 0, "sin instrumento el campo debía desaparecer");
  await row.locator(".measure-instrument").selectOption(densimetro);
  await field.waitFor();
  assert((await field.inputValue()) === "0.005", `debía conservar 0.005, vi "${await field.inputValue()}"`);

  step("estudiante: una apreciación que no es un número frena la entrega");
  await field.fill("");
  await field.pressSequentially("1e");
  await row.locator(".measure-value").first().fill("1.013");
  await sPage.selectOption("#subgroup-select", "1");
  await sPage.waitForLoadState("networkidle");
  await sPage.click("#submit-button");
  assert(await field.evaluate((el) => el.matches(":invalid")), "el navegador debía marcar la apreciación como inválida");
  await sPage.waitForTimeout(500);
  const blocked = (await getJson(page, "/api/submissions")).filter((s) => s.practice_id === ID);
  assert(blocked.length === 0, "con una apreciación que no es un número no debía guardarse la entrega");

  step("estudiante: una apreciación 0 se rechaza y no guarda nada");
  await field.fill("0");
  await sPage.click("#submit-button");
  const message = await field.evaluate((el) => (el.matches(":invalid") ? el.validationMessage : null));
  assert(message === "La apreciación tiene que ser un número mayor que 0.", `el navegador debía frenar el 0, vi ${message}`);
  await sPage.waitForTimeout(500);
  const saved = (await getJson(page, "/api/submissions")).filter((s) => s.practice_id === ID);
  assert(saved.length === 0, "con apreciación 0 no debía guardarse la entrega");

  step("estudiante: sin lecturas la apreciación inválida no frena la entrega");
  const invalid = () => field.evaluate((el) => el.matches(":invalid"));
  await row.locator(".measure-value").first().fill("");
  assert(!(await invalid()), "sin lecturas el campo no debía quedar inválido");
  await field.fill("-1");
  assert(!(await invalid()), "sin lecturas una apreciación negativa no debía frenar la entrega");
  await row.locator(".measure-value").first().fill("1.013");
  assert(await invalid(), "al cargar una lectura la apreciación debía volver a ser inválida");

  step("estudiante: si la unidad de la escala cambió, se rechaza y al recargar se avisa");
  const scaleId = await row.locator(".measure-scale").inputValue();
  const setScale = (unit, appreciation) =>
    apiPost(page, `/api/instruments/${densimetro}/scales/${scaleId}`, {
      label: "Principal",
      step: 0.001,
      appreciation,
      b_model: "apreciacion",
      unit,
    });
  const lost = sPage.locator("#measurement-fields .warnings", {
    hasText: "Tu apreciación anterior (0,002 g/cm3) no se recuperó porque la escala cambió.",
  });
  const reopen = async () => {
    await sPage.reload();
    await sPage.waitForSelector("#app-shell:not(.hidden)");
    await sPage.click(`#practice-nav-children .nav-child:has-text("${NAME}")`);
  };
  await field.fill("0.002");
  await setScale("kg/m3", 0.003);
  await sPage.click("#submit-button");
  await sPage.waitForSelector('#submit-status:has-text("la unidad de la escala cambió")', { timeout: 15_000 });
  await reopen();
  await lost.waitFor();
  assert((await field.inputValue()) === "0.003", `el borrador debía mostrar la de la escala, vi "${await field.inputValue()}"`);
  await setScale("g/cm3", 0.001);
  await reopen();
  await field.waitFor();
  await sPage.waitForLoadState("networkidle");
  assert((await field.inputValue()) === "0.002", `con la unidad original debía volver 0.002, vi "${await field.inputValue()}"`);
  assert((await lost.count()) === 0, "sin cambios en la escala no debía haber aviso");

  step("estudiante: el aviso de la apreciación perdida sigue al guardar y recargar hasta que la cambia");
  const drafted = (key, value) =>
    sPage.waitForFunction(
      ([id, key, value]) =>
        Object.keys(localStorage).some((k) =>
          k.startsWith("quantify-draft:") &&
          JSON.parse(localStorage.getItem(k)).measurements?.some((m) => m.quantity_id === id && String(m[key]) === value),
        ),
      [rho.id, key, value],
    );
  await setScale("kg/m3", 0.003);
  await reopen();
  await lost.waitFor();
  await sPage.waitForLoadState("networkidle");
  for (const reading of ["1.014", "1.015"]) {
    await row.locator(".measure-value").first().fill(reading);
    await drafted("values", reading);
    await reopen();
    await field.waitFor();
    await sPage.waitForLoadState("networkidle");
    assert((await lost.count()) === 1, "el aviso debía seguir después de guardar el borrador y recargar");
  }
  const toSend = await sPage.evaluate(() => import("/forms.js").then((m) => m.collectMeasurements()));
  assert(toSend.every((m) => !("lost_appreciation" in m)), `lo que se entrega no debía cambiar, vi ${JSON.stringify(toSend)}`);
  await field.fill("0.004");
  await field.blur();
  assert((await lost.count()) === 0, "al cambiar la apreciación debía irse el aviso");
  await drafted("appreciation", "0.004");
  await reopen();
  await field.waitFor();
  await sPage.waitForLoadState("networkidle");
  assert((await field.inputValue()) === "0.004", `debía volver 0.004, vi "${await field.inputValue()}"`);
  assert((await lost.count()) === 0, "después de cambiarla el aviso no debía volver");
  await setScale("g/cm3", 0.001);
  await reopen();
  await field.waitFor();
  await sPage.waitForLoadState("networkidle");
  await sPage.selectOption("#subgroup-select", "1");
  await sPage.waitForLoadState("networkidle");

  step("estudiante: si fallan los instrumentos ve el error y el borrador queda igual");
  const INSTRUMENTS = "**/api/instruments?*";
  const failInstruments = (target) =>
    target.route(INSTRUMENTS, (route) => route.fulfill({ status: 500, json: { error: "Falla al leer los instrumentos" } }));
  const formError = (target) => target.locator('#measurement-fields [role="alert"]:has-text("Falla al leer los instrumentos")');
  const retry = (target) => target.click("#measurement-fields [data-form-retry]");
  const posts = [];
  sPage.on("request", (request) => request.method() === "POST" && posts.push(request.url()));
  const submitBlocked = async () => {
    posts.length = 0;
    await sPage.click("#submit-button");
    await sPage.waitForSelector('#submit-status:has-text("No hay un formulario cargado.")');
    await sPage.waitForTimeout(500);
    assert(posts.length === 0, `sin formulario no debía enviarse nada, vi ${posts}`);
  };
  const drafts = () =>
    sPage.evaluate(() => JSON.stringify(Object.entries(localStorage).filter(([k]) => k.startsWith("quantify-draft:")).sort()));
  await field.fill("0.005");
  await drafted("appreciation", "0.005");
  const scaleBefore = await row.locator(".measure-scale").inputValue();
  const before = await drafts();
  await failInstruments(sPage);
  await reopen();
  await formError(sPage).waitFor();
  await sPage.waitForLoadState("networkidle");
  if (await sPage.locator("#subgroup-select").isEnabled()) {
    await sPage.selectOption("#subgroup-select", "1");
    await sPage.waitForLoadState("networkidle");
    await formError(sPage).waitFor();
  }
  assert(await sPage.isVisible("#measurement-fields [data-form-retry]"), "debía ofrecer Reintentar");
  assert((await sPage.locator(".measure-instrument").count()) === 0, "no debía mostrar selectores vacíos");
  await sPage.evaluate(() => document.querySelector("#measurement-fields").dispatchEvent(new Event("input", { bubbles: true })));
  await sPage.waitForTimeout(500);
  await sPage.evaluate(() => window.dispatchEvent(new Event("pagehide")));
  assert((await drafts()) === before, "el borrador no debía cambiar");
  await submitBlocked();
  assert((await drafts()) === before, "intentar entregar no debía cambiar el borrador");

  step("estudiante: al reintentar con el teclado el foco queda en el formulario");
  const focusIs = (selector) => sPage.waitForFunction((s) => document.activeElement.matches(s), `#measurement-fields ${selector}`);
  const alerts = await watchAlerts(sPage);
  const retryFails = async (when) => {
    await alerts.clear();
    const retried = await sPage.locator("#measurement-fields [data-form-retry]").elementHandle();
    await retried.press("Enter");
    await sPage.waitForFunction((el) => !el.isConnected, retried);
    await focusIs("[data-form-retry]");
    await alerts.once(when);
  };
  await retryFails("al reintentar la carga");
  await sPage.unroute(INSTRUMENTS);
  const held = await holdRoute(sPage, /\/api\/instruments\?/, "Falla al leer los instrumentos");
  await sPage.keyboard.press("Enter");
  await held.arrived;
  await sPage.focus("#group-select");
  await held.release();
  await formError(sPage).waitFor();
  await sPage.waitForTimeout(100);
  assert(await sPage.evaluate(() => document.activeElement.id === "group-select"), "no debía mover el foco que la persona cambió");
  await sPage.unroute(/\/api\/instruments\?/);
  await sPage.focus("#measurement-fields [data-form-retry]");
  await sPage.keyboard.press("Enter");
  await focusIs(".measure-instrument");
  await failInstruments(sPage);
  await reopen();
  await formError(sPage).waitFor();
  await sPage.waitForLoadState("networkidle");

  step("estudiante: al reintentar vuelve todo lo que había cargado");
  await sPage.unroute(INSTRUMENTS);
  await retry(sPage);
  await field.waitFor();
  await sPage.waitForLoadState("networkidle");
  assert((await row.locator(".measure-instrument").inputValue()) === densimetro, "debía volver el instrumento");
  assert((await row.locator(".measure-scale").inputValue()) === scaleBefore, "debía volver la escala");
  assert((await field.inputValue()) === "0.005", `debía volver 0.005, vi "${await field.inputValue()}"`);
  assert((await row.locator(".measure-value").first().inputValue()) === "1.015", "debía volver la lectura");
  assert((await sPage.locator("#measurement-fields .warnings").count()) === 0, "no debía haber avisos");

  step("estudiante: cambia la apreciación y entrega");
  await field.fill("0.002");
  await sPage.fill("#student-comment", "medido a 20 grados");
  await sPage.click("#submit-button");
  await sPage.waitForSelector('#submit-status:has-text("Entrega guardada")', { timeout: 15_000 });

  step("docente: el detalle muestra la apreciación ingresada");
  const [submission] = (await getJson(page, "/api/submissions")).filter((s) => s.practice_id === ID);
  assert(submission, "la entrega debía estar en la lista del docente");
  const detail = await getJson(page, `/api/submissions/${submission.id}`);
  const q = detail.analysis.quantities.find((x) => x.symbol === "rho");
  assert(q.appreciation?.value === 0.002, `el análisis debía usar 0.002: ${JSON.stringify(q.appreciation)}`);
  await page.evaluate((id) => import("/submissions.js").then((mod) => mod.openSubmissionWorkspace(id)), submission.id);
  await page.waitForSelector("text=apreciación ingresada 0,002");
  await page.screenshot({ path: join(ARTIFACTS, "apreciacion-detalle.png"), fullPage: true });

  step("estudiante: al editar vuelve la apreciación ingresada");
  await sPage.reload();
  await sPage.waitForSelector("#app-shell:not(.hidden)");
  await sPage.click(`#practice-nav-children .nav-child:has-text("${NAME}")`);
  await sPage.click(".view-existing-btn");
  await sPage.click(".edit-submission-btn");
  await field.waitFor();
  assert((await field.inputValue()) === "0.002", `al editar debía volver 0.002, vi "${await field.inputValue()}"`);

  step("estudiante: si fallan los instrumentos al editar, sigue editando y guarda después de reintentar");
  await failInstruments(sPage);
  await reopen();
  await sPage.click(".view-existing-btn");
  await sPage.click(".edit-submission-btn");
  await formError(sPage).waitFor();
  await submitBlocked();
  assert((await sPage.textContent("#practica-title")).startsWith("Editar"), "debía seguir en modo edición");
  assert((await sPage.inputValue("#student-comment")) === "medido a 20 grados", "con el error debía verse el comentario de esta entrega");
  await sPage.unroute(INSTRUMENTS);
  await retry(sPage);
  await field.waitFor();
  assert((await sPage.textContent("#practica-title")).startsWith("Editar"), "al reintentar debía seguir en modo edición");
  assert((await row.locator(".measure-instrument").inputValue()) === densimetro, "debía volver el instrumento entregado");
  assert((await field.inputValue()) === "0.002", `debía volver 0.002, vi "${await field.inputValue()}"`);
  assert((await sPage.inputValue("#student-comment")) === "medido a 20 grados", "debía volver el comentario");
  const edited = sPage.waitForResponse((r) => r.url().endsWith(`/api/submissions/${submission.id}/edit`));
  await sPage.click("#submit-button");
  assert((await edited).ok(), "debía guardar los cambios");
  await sPage.waitForSelector(`.toast:has-text("Cambios guardados")`);
  await sPage.waitForLoadState("networkidle");

  step("docente: cambia la unidad de la escala y al editar vuelve el valor de la escala");
  await setScale("kg/m3", 0.003);
  await sPage.reload();
  await sPage.waitForSelector("#app-shell:not(.hidden)");
  await sPage.click(`#practice-nav-children .nav-child:has-text("${NAME}")`);
  await sPage.click(".view-existing-btn");
  await sPage.click(".edit-submission-btn");
  await field.waitFor();
  assert((await field.inputValue()) === "0.003", `con otra unidad debía mostrar la de la escala, vi "${await field.inputValue()}"`);
  await lost.waitFor();
  const notices = sPage.locator("#measurement-fields .warnings");
  assert((await notices.count()) === 1, "debía haber un solo aviso");

  step("estudiante: con la escala retirada ve los dos avisos y cambiar la apreciación saca solo el suyo");
  await sPage.route("**/api/instruments?*", async (route) => {
    const response = await route.fetch();
    const instruments = await response.json();
    instruments.find((i) => i.id === densimetro).scales[0].id = "otra-escala";
    await route.fulfill({ response, json: instruments });
  });
  await reopen();
  await sPage.click(".view-existing-btn");
  await sPage.click(".edit-submission-btn");
  await lost.waitFor();
  const retired = notices.filter({ hasText: "ya no está en el instrumento" });
  assert((await notices.count()) === 2 && (await retired.count()) === 1, "debían verse los dos avisos");
  await field.fill("0.004");
  assert((await notices.count()) === 2, "mientras escribe la apreciación, el aviso con la anterior debía seguir");
  await field.blur();
  assert((await lost.count()) === 0, "al cambiar la apreciación debía irse su aviso");
  assert((await retired.count()) === 1, "el aviso de la escala retirada debía quedar");
  await sPage.unroute("**/api/instruments?*");

  step("estudiante: al cancelar, el aviso del instrumento retirado sigue al recargar hasta que elige otro");
  await sPage.route("**/api/instruments?*", async (route) => {
    const response = await route.fetch();
    const instruments = await response.json();
    instruments.find((i) => i.id === densimetro).id = "otro-densimetro";
    await route.fulfill({ response, json: instruments });
  });
  await sPage.reload();
  await sPage.waitForSelector("#app-shell:not(.hidden)");
  await sPage.click('.tab.student-only[data-view="submissions"]');
  await sPage.click(`.submission-item:has-text("${NAME}")`);
  sPage.once("dialog", (dialog) => dialog.accept());
  await sPage.click(".cancel-submission-btn");
  const reloadForm = async () => {
    await sPage.reload();
    await sPage.waitForFunction((id) => document.querySelector("#measurement-fields").dataset.practiceId === id, ID);
    await sPage.evaluate(() => import("/navigation.js").then((m) => m.selectView("practica")));
  };
  const gone = sPage.locator("#measurement-fields .warnings", { hasText: "ya no está disponible en el curso" });
  await gone.waitFor();
  await sPage.fill("#student-comment", "sigo editando");
  await sPage.waitForTimeout(500);
  await reloadForm();
  assert((await gone.count()) === 1, "el aviso debía seguir después de recargar");
  assert((await lost.count()) === 1, "el aviso de la apreciación también debía seguir después de recargar");
  assert((await sPage.inputValue("#student-comment")) === "sigo editando", "debía volver el borrador ya guardado");
  const payload = await sPage.evaluate(() => import("/forms.js").then((m) => m.collectMeasurements()));
  assert(payload.every((m) => m.instrument_id === null && !("retired" in m)), `lo que se entrega no debía cambiar, vi ${JSON.stringify(payload)}`);
  await row.locator(".measure-instrument").selectOption("otro-densimetro");
  assert((await gone.count()) === 0, "al elegir un instrumento debía irse el aviso");
  await sPage.waitForTimeout(500);
  await reloadForm();
  assert((await gone.count()) === 0, "con otro instrumento el aviso no debía volver");
  assert((await lost.count()) === 0, "con otro instrumento tampoco debía volver el de la apreciación");
  await sPage.unroute("**/api/instruments?*");

  step("docente: los datos de ejemplo conservan la apreciación sin pedir confirmación");
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab.teacher-only[data-view="practices"]');
  await page.click(`[data-practice-open][data-practice-id="${ID}"]`);
  await page.click("[data-practice-try-draft]");
  await page.waitForSelector("#draft-preview-fill:not([disabled])");
  const preview = page.locator(`#measurement-fields .measurement-row[data-quantity-id="${rho.id}"]`);
  await preview.locator(".measure-instrument").selectOption(densimetro);
  await preview.locator(".measure-appreciation").fill("0.004");
  let asked = false;
  page.once("dialog", (d) => { asked = true; return d.dismiss(); });
  await page.click("#draft-preview-fill");
  assert(!asked, "una apreciación sola no debía pedir confirmación");
  assert((await preview.locator(".measure-value").first().inputValue()) !== "", "debía cargar los datos de ejemplo");
  assert((await preview.locator(".measure-appreciation").inputValue()) === "0.004", "debía conservar la apreciación");

  step("docente: si fallan los instrumentos al probar el borrador, al reintentar sigue lo que cargó");
  const reloadPreview = () => page.evaluate(() => import("/forms.js").then((m) => m.loadSubmissionForm()));
  const reading = preview.locator(".measure-value").first();
  await reading.fill("1.234");
  await failInstruments(page);
  await reloadPreview();
  await formError(page).waitFor();
  await reloadPreview();
  await formError(page).waitFor();
  await page.unroute(INSTRUMENTS);
  await retry(page);
  await page.waitForSelector("#draft-preview-fill:not([disabled])");
  assert((await reading.inputValue()) === "1.234", `debía seguir la lectura, vi "${await reading.inputValue()}"`);
  assert((await preview.locator(".measure-instrument").inputValue()) === densimetro, "debía seguir el instrumento");
  assert((await preview.locator(".measure-appreciation").inputValue()) === "0.004", "debía seguir la apreciación");

  step("docente: si sale de la prueba después del error, al volver empieza de cero");
  await failInstruments(page);
  await reloadPreview();
  await formError(page).waitFor();
  await page.unroute(INSTRUMENTS);
  await page.click("#draft-preview-back");
  await page.click("[data-practice-try-draft]");
  await page.waitForSelector("#draft-preview-fill:not([disabled])");
  assert((await reading.inputValue()) === "", `no debía volver la lectura anterior, vi "${await reading.inputValue()}"`);

  const previewReady = () => page.waitForSelector("#draft-preview-fill:not([disabled])");
  const retryPreview = async () => {
    await failInstruments(page);
    await reloadPreview();
    await formError(page).waitFor();
    await page.unroute(INSTRUMENTS);
    await retry(page);
    await previewReady();
  };

  step("docente: si sale de la prueba mientras carga, la respuesta no trae lo anterior");
  await reading.fill("1.5");
  await failInstruments(page);
  await reloadPreview();
  await formError(page).waitFor();
  await page.unroute(INSTRUMENTS);
  const late = await holdRoute(page, /\/api\/instruments\?/);
  await retry(page);
  await late.arrived;
  await page.click("#draft-preview-back");
  assert(!(await page.evaluate(() => document.querySelector("#measurement-fields").inert)), "el formulario no debía quedar bloqueado");
  await late.release();
  await page.waitForLoadState("networkidle");
  await page.waitForTimeout(100);
  assert((await page.evaluate(() => import("/state.js").then((m) => m.state.practiceForm))) === null, "la respuesta tardía no debía armar el formulario");
  await page.unroute(/\/api\/instruments\?/);
  await page.click("[data-practice-try-draft]");
  await previewReady();
  assert((await reading.inputValue()) === "", `no debía volver la lectura, vi "${await reading.inputValue()}"`);

  step("docente: el aviso de la apreciación perdida sigue al reintentar en la prueba");
  await preview.locator(".measure-instrument").selectOption(densimetro);
  await preview.locator(".measure-appreciation").fill("0.004");
  const unitBefore = (await getJson(page, `/api/instruments?course_id=${await page.inputValue("#course-select")}`))
    .find((i) => i.id === densimetro).scales.find((s) => s.id === scaleId).unit;
  await setScale(unitBefore === "g/cm3" ? "kg/m3" : "g/cm3", 0.003);
  const lostInPreview = page.locator("#measurement-fields .warnings", { hasText: "Tu apreciación anterior" });
  await reloadPreview();
  await previewReady();
  assert((await lostInPreview.count()) === 1, "debía avisar que la apreciación no se recuperó");
  await retryPreview();
  assert((await lostInPreview.count()) === 1, "el aviso debía seguir después de reintentar");
  await page.click("#draft-preview-back");

  const openPreview = async (id) => {
    await page.evaluate((id) => import("/forms.js").then((m) => m.openDraftPreview(id)), id);
    await previewReady();
  };

  step("docente: en la prueba los cronómetros siguen al reintentar, también el que está en marcha");
  await apiPost(page, "/api/practices", { name: "Cronos", analysis_kind: "estadistico" });
  const timers = [];
  for (const symbol of ["ta", "tb", "tc"]) {
    timers.push(await apiPost(page, "/api/practices/cronos/quantities", { symbol, name: symbol, unit: "s", quantity: "tiempo", repeated: true, input_widget: "cronometro" }));
  }
  await openPreview("cronos");
  const timer = (i) => page.locator(`#measurement-fields .measurement-row[data-quantity-id="${timers[i].id}"]`);
  const count = (i) => timer(i).locator(".chrono-count").textContent();
  await timer(0).locator(".chrono-start").click();
  await timer(0).locator(".chrono-mark").click();
  await timer(0).locator(".chrono-mark").click();
  await timer(0).locator(".chrono-stop").click();
  await timer(1).locator(".chrono-start").click();
  await timer(1).locator(".chrono-mark").click();
  await timer(2).locator(".chrono-start").click();
  await retryPreview();
  assert((await count(0)).startsWith("2 marcas"), `debían volver las marcas, vi ${await count(0)}`);
  assert((await count(1)).startsWith("1 marca "), `debía seguir la marca, vi ${await count(1)}`);
  await page.waitForFunction(() => document.activeElement.id === "measurement-fields");
  await page.keyboard.press("Space");
  assert((await count(2)).startsWith("1 marca "), `después de reintentar la barra espaciadora debía marcar, vi ${await count(2)}`);
  await timer(1).locator(".chrono-mark").click();
  assert((await count(1)).startsWith("2 marcas") && (await count(2)).startsWith("1 marca "), "los cronómetros en marcha debían seguir marcando");
  await page.click("#draft-preview-back");
  const left = await page.evaluate(async () => {
    const { state } = await import("/state.js");
    const space = new KeyboardEvent("keydown", { code: "Space", bubbles: true, cancelable: true });
    document.body.dispatchEvent(space);
    return [document.querySelector("#measurement-fields").children.length, state.chronometers.size, space.defaultPrevented];
  });
  assert(JSON.stringify(left) === "[0,0,false]", `al salir de la prueba no debía quedar ningún cronómetro, vi ${JSON.stringify(left)}`);
  await openPreview("cronos");
  for (const i of [0, 1, 2]) assert((await count(i)).startsWith("0 marcas"), "al volver a entrar los cronómetros debían empezar de cero");
  await page.click("#draft-preview-fill");
  const example = await timer(0).locator(".measure-value").first().inputValue();
  assert(example !== "", "debía cargar el ejemplo");
  await retryPreview();
  assert((await timer(0).locator(".measure-value").first().inputValue()) === example, "debían seguir los datos de ejemplo");
  await page.click("#draft-preview-back");

  step("docente: en la prueba una fila a medio llenar sigue al reintentar");
  await apiPost(page, "/api/practices", { name: "Filas", analysis_kind: "regresion_lineal" });
  for (const symbol of ["x", "z"]) {
    await apiPost(page, "/api/practices/filas/quantities", { symbol, name: symbol, unit: "m", quantity: "longitud", per_point: true, repeated: false, input_widget: "teclado" });
  }
  await openPreview("filas");
  const cells = page.locator("#measurement-fields .series-value");
  await cells.nth(0).fill("1");
  await cells.nth(3).fill("2");
  await retryPreview();
  const shown = await cells.evaluateAll((inputs) => inputs.slice(0, 4).map((input) => input.value));
  assert(JSON.stringify(shown) === JSON.stringify(["1", "", "", "2"]), `debían seguir las filas incompletas, vi ${JSON.stringify(shown)}`);

  step("estudiante: si el subgrupo ya tiene un informe no quedan las pestañas de las partes");
  await apiPost(page, "/api/practices", { name: "Partida", analysis_kind: "estadistico" });
  for (const symbol of ["p", "q"]) {
    const part = await apiPost(page, "/api/practices/partida/parts", { title: `Parte ${symbol}` });
    const section = await apiPost(page, "/api/practices/partida/sections", { title: `Datos ${symbol}`, part_id: part.id });
    const quantity = await apiPost(page, "/api/practices/partida/quantities", { symbol, name: symbol, unit: "m", quantity: "longitud", repeated: false, input_widget: "teclado" });
    await apiPost(page, `/api/practices/partida/quantities/${quantity.id}/section`, { section_id: section.id });
    await apiPost(page, "/api/practices/partida/results", { symbol: `r${symbol}`, name: "Salida", unit: "m", formula: symbol, is_final: true, section_id: section.id });
  }
  await apiPost(page, "/api/practices/partida/status", { status: "publicada" });
  await apiPost(page, `/api/academic/courses/${submission.course_id}/practices`, { practice_id: "partida" });
  await sPage.reload();
  const openParts = () => sPage.click('#practice-nav-children .nav-child:has-text("Partida")');
  const partTabs = sPage.locator("#practice-part-tabs .part-tab");
  for (const [found, text] of [
    [{ is_member: true }, "Ya sos miembro"],
    [{ is_member: false }, "ya tiene un informe"],
  ]) {
    await openParts();
    await partTabs.first().waitFor();
    await sPage.waitForLoadState("networkidle");
    await sPage.route("**/api/submissions/existing?*", (route) => route.fulfill({ json: { submission_id: "otra", ...found } }));
    await openParts();
    await sPage.waitForSelector(`#measurement-fields .edit-banner:has-text("${text}")`);
    assert((await partTabs.count()) === 0, `con el aviso «${text}» no debían verse las pestañas`);
    await sPage.unroute("**/api/submissions/existing?*");
  }

  step("estudiante: si no se puede saber si ya hay un informe ve el error y no pierde nada");
  const EXISTING = /\/api\/submissions\/existing\?/;
  const LOST = "Falla al buscar el informe";
  const failExisting = () => sPage.route(EXISTING, (route) => route.fulfill({ status: 500, json: { error: LOST } }));
  const existingError = sPage.locator(`#measurement-fields [role="alert"]:has-text("${LOST}")`);
  const partReading = sPage.locator("#measurement-fields .measure-value").first();
  await openParts();
  await partReading.waitFor();
  await sPage.waitForLoadState("networkidle");
  await partReading.fill("2.5");
  await partReading.blur();
  await sPage.waitForTimeout(500);
  await sPage.waitForFunction(() => Object.entries(localStorage).some(([k, v]) => k.endsWith(":partida") && v.includes("2.5")));
  const kept = await drafts();
  await failExisting();
  await openParts();
  await existingError.waitFor();
  await sPage.waitForLoadState("networkidle");
  await sPage.selectOption("#subgroup-select", "1");
  await sPage.waitForLoadState("networkidle");
  await existingError.waitFor();
  await submitBlocked();
  assert((await drafts()) === kept, "el borrador no debía cambiar");

  step("estudiante: si al reintentar queda un aviso sin controles, el foco va al aviso");
  await sPage.unroute(EXISTING);
  await sPage.route(EXISTING, (route) => route.fulfill({ json: { submission_id: "otra", is_member: false } }));
  await sPage.focus("#measurement-fields [data-form-retry]");
  await sPage.keyboard.press("Enter");
  await sPage.waitForSelector('#measurement-fields .edit-banner:has-text("ya tiene un informe")');
  await sPage.waitForFunction(() => document.activeElement.id === "measurement-fields", null, { timeout: 5_000 });
  await sPage.unroute(EXISTING);
  await failExisting();
  await openParts();
  await existingError.waitFor();
  await sPage.unroute(EXISTING);
  await retry(sPage);
  await partTabs.first().waitFor();
  assert((await partReading.inputValue()) === "2.5", `al reintentar debía volver la lectura, vi "${await partReading.inputValue()}"`);
  await sPage.waitForLoadState("networkidle");

  step("estudiante: si la consulta falla al cambiar de subgrupo, sigue el formulario abierto con un aviso para reintentar");
  await sPage.waitForFunction(() => !document.querySelector(".toast"));
  const formNotice = sPage.locator("#measurement-fields [data-form-notice]");
  const pickSubgroup = async () => {
    const other = await sPage.locator("#subgroup-select").evaluate((el) => [...el.options].find((o) => o.value && o.value !== el.value).value);
    await sPage.selectOption("#subgroup-select", other);
    return other;
  };
  const stillOpen = async (value, count) => {
    assert((await partReading.getAttribute("data-same")) === "1" && (await partReading.inputValue()) === value, "no debía rehacer el formulario");
    assert((await formNotice.count()) === count, `debía haber ${count} avisos, vi ${await formNotice.count()}`);
    assert((await sPage.locator(".toast").count()) === 0, "no debía avisar también con un mensaje pasajero");
    assert(!(await sPage.evaluate(() => document.querySelector("#measurement-fields").inert)), "el formulario no debía quedar bloqueado");
  };
  await failExisting();
  await partReading.fill("2.75");
  await partReading.evaluate((el) => (el.dataset.same = "1"));
  await alerts.clear();
  await pickSubgroup();
  await existingError.waitFor({ timeout: 5_000 });
  await alerts.once("al cambiar de subgrupo");
  await stillOpen("2.75", 1);
  await partReading.fill("2.8");
  await sPage.waitForFunction(() => Object.entries(localStorage).some(([k, v]) => k.endsWith(":partida") && v.includes("2.8")));
  await retryFails("al reintentar la consulta");
  await stillOpen("2.8", 1);
  await pickSubgroup();
  await sPage.waitForLoadState("networkidle");
  await stillOpen("2.8", 1);
  await sPage.unroute(EXISTING);
  await sPage.focus("#measurement-fields [data-form-retry]");
  await sPage.keyboard.press("Enter");
  await formNotice.waitFor({ state: "detached" });
  await focusIs(".measurement-row :is(input, select)");
  await stillOpen("2.8", 0);

  step("estudiante: la falla de una consulta vieja no deja un aviso si la siguiente salió bien");
  const target = await sPage.locator("#subgroup-select").evaluate((el) => [...el.options].find((o) => o.value && o.value !== el.value).value);
  const superseded = await holdRoute(sPage, EXISTING, LOST, (request) => request.url().includes(`subgroup_number=${target}`));
  await pickSubgroup();
  await superseded.arrived;
  await Promise.all([sPage.waitForResponse((r) => EXISTING.test(r.url()) && r.status() === 200), pickSubgroup()]);
  await superseded.release();
  await sPage.waitForLoadState("networkidle");
  await sPage.waitForTimeout(100);
  await stillOpen("2.8", 0);
  await sPage.unroute(EXISTING);

  step("estudiante: el aviso se va al volver a armar el formulario");
  await failExisting();
  await pickSubgroup();
  await existingError.waitFor();
  await sPage.unroute(EXISTING);
  await openParts();
  await formNotice.waitFor({ state: "detached" });
  await partReading.waitFor();

  step("estudiante: la falla de una consulta vieja no toca el formulario nuevo");
  for (const ask of [() => sPage.selectOption("#subgroup-select", { index: 1 }), openParts]) {
    await sPage.waitForSelector('#measurement-fields[data-practice-id="partida"]');
    const old = await holdRoute(sPage, EXISTING, LOST);
    await ask();
    await old.arrived;
    await sPage.click(`#practice-nav-children .nav-child:has-text("${NAME}")`);
    await old.release();
    await row.waitFor();
    await sPage.waitForLoadState("networkidle");
    await sPage.waitForTimeout(100);
    assert((await existingError.count()) === 0 && (await sPage.locator(".toast").count()) === 0, "no debía mostrar el error de la consulta vieja");
    await sPage.unroute(EXISTING);
    await openParts();
  }

  step("por determinación: la que no tiene marcas vuelve como cronómetro");
  const swings = "/api/practices/vaivenes";
  await apiPost(page, "/api/practices", { name: "Vaivenes", analysis_kind: "estadistico" });
  await apiPost(page, `${swings}/determinations`, { determinations: { count: 2, label: "Medida", average: true, display: "bloques" } });
  await apiPost(page, `${swings}/quantities`, { symbol: "v", name: "Vaivén", unit: "s", quantity: "tiempo", repeated: true, input_widget: "cronometro", per_determination: true });
  await apiPost(page, `${swings}/results`, { symbol: "y", name: "Salida", unit: "s", formula: "v", is_final: true });
  await apiPost(page, `${swings}/status`, { status: "publicada" });
  await apiPost(page, `/api/academic/courses/${submission.course_id}/practices`, { practice_id: "vaivenes" });
  const swing = (target, i) => target.locator(`#measurement-fields .measurement-row[data-operator-index="${i}"]`);
  const openSwings = async () => {
    await sPage.reload();
    await sPage.click('#practice-nav-children .nav-child:has-text("Vaivenes")');
    await swing(sPage, 1).waitFor();
    await sPage.waitForLoadState("networkidle");
  };
  const reopenPreview = async () => {
    await reloadPreview();
    await previewReady();
  };
  await openSwings();
  await openPreview("vaivenes");
  for (const [target, again] of [[sPage, openSwings], [page, reopenPreview]]) {
    for (const button of ["start", "mark", "mark", "stop"]) await swing(target, 0).locator(`.chrono-${button}`).click();
    await again();
    assert((await swing(target, 0).locator(".chrono-count").textContent()).startsWith("2 marcas"), "debían volver las marcas");
    assert((await swing(target, 1).locator(".chrono-start").count()) === 1, "la determinación sin marcas debía seguir con cronómetro");
  }

  step("estudiante: al reintentar la consulta con un cronómetro en marcha, la barra espaciadora sigue marcando");
  const spaceMarks = async (expected) => {
    await sPage.keyboard.press("Space");
    const text = await swing(sPage, 1).locator(".chrono-count").textContent();
    assert(text.startsWith(expected), `la barra espaciadora debía dejar ${expected}, vi ${text}`);
  };
  await failExisting();
  await swing(sPage, 1).locator(".chrono-start").click();
  await pickSubgroup();
  await existingError.waitFor();
  await sPage.unroute(EXISTING);
  const pending = await holdRoute(sPage, EXISTING, LOST);
  await retry(sPage);
  await pending.arrived;
  await spaceMarks("1 marca ");
  await pending.release();
  await existingError.waitFor();
  await sPage.waitForFunction(() => document.activeElement.id === "measurement-fields");
  await spaceMarks("2 marcas");
  await sPage.unroute(EXISTING);
  await retry(sPage);
  await formNotice.waitFor({ state: "detached" });
  await sPage.waitForFunction(() => document.activeElement.id === "measurement-fields");
  await spaceMarks("3 marcas");

  step("docente: en la prueba las lecturas escritas siguen en su fila");
  page.removeAllListeners("dialog");
  page.once("dialog", (d) => d.accept());
  await page.click("#draft-preview-fill");
  for (const input of await swing(page, 1).locator(".measure-value").all()) await input.fill("");
  const typedSwing = await swing(page, 0).locator(".measure-value").first().inputValue();
  await reopenPreview();
  assert((await swing(page, 0).locator(".measure-value").first().inputValue()) === typedSwing, "las lecturas escritas debían seguir en su fila");
  assert((await swing(page, 1).locator(".chrono-start").count()) === 1, "sin lecturas debía volver el cronómetro");
});
