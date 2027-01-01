import { join } from "node:path";
import { ARTIFACTS, STUDENT, TEACHER, apiPost, assert, step, withE2E } from "./lib.mjs";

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

  step("estudiante: cambia la apreciación y entrega");
  await field.fill("0.002");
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
});
