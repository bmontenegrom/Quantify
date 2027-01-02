import { join } from "node:path";
import { ARTIFACTS, STUDENT, TEACHER, apiPost, assert, openPractice, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8178";
const NAME = "Operadores";
const ID = "operadores";

const getJson = (page, url) => page.evaluate(async (u) => (await fetch(u)).json(), url);

await withE2E({ port: PORT, dbName: "quantify-operadores.db" }, async ({ login }) => {
  step("docente: crea una práctica estadística con dos operadores (determinaciones) y la habilita en el curso");
  const { page } = await login(TEACHER, "docente");
  const base = `/api/practices/${ID}`;
  await apiPost(page, "/api/practices", { name: NAME, analysis_kind: "estadistico" });
  await apiPost(page, `${base}/determinations`, {
    determinations: { count: 2, label: "Operador", average: false, display: "bloques" },
  });
  const t = await apiPost(page, `${base}/quantities`, {
    symbol: "t",
    name: "Tiempo",
    unit: "s",
    repeated: true,
    quantity: "tiempo",
    input_widget: "teclado",
    per_determination: true,
  });
  const timed = await apiPost(page, `${base}/quantities`, {
    symbol: "T",
    name: "Periodo",
    unit: "s",
    repeated: true,
    quantity: "tiempo",
    input_widget: "cronometro",
    optional: true,
    per_determination: true,
  });
  await apiPost(page, `${base}/results`, { symbol: "y", name: "Salida", unit: "s", formula: "t", is_final: true });
  await apiPost(page, `${base}/status`, { status: "publicada" });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab.teacher-only[data-view="courses"]');
  await page.click("[data-course-open]");
  await page.selectOption('#course-practice-form select[name="practice_id"]', ID);
  await page.click('#course-practice-form button[type="submit"]');
  await page.waitForSelector(`[data-disable-practice][data-practice-id="${ID}"]`);

  step("estudiante: cada operador elige su instrumento");
  const { page: sPage } = await login(STUDENT, "estudiante");
  await sPage.click(`#practice-nav-children .nav-child:has-text("${NAME}")`);
  const group = sPage.locator(`#measurement-fields .operator-quantity[data-quantity-id="${t.id}"]`);
  await group.waitFor();
  const labels = await group.locator(".operator-label").allTextContents();
  assert(labels.join("|") === "Operador 1|Operador 2", `rótulos inesperados: ${labels}`);
  const rows = group.locator(".measurement-row");
  const instrumentOf = (i) => rows.nth(i).locator(".measure-instrument");
  const scaleOf = (i) => rows.nth(i).locator(".measure-scale");
  assert((await group.locator(".measure-instrument").count()) === 2, "cada operador debía tener su selector de instrumento");
  const instrumentId = await instrumentOf(0)
    .locator("option")
    .evaluateAll((opts) => opts.map((o) => o.value).find((v) => v !== ""));
  assert(instrumentId, "debía haber un instrumento de tiempo en el curso");
  await instrumentOf(0).selectOption(instrumentId);
  const scaleId = await scaleOf(0)
    .locator("option")
    .evaluateAll((opts) => opts.map((o) => o.value).find((v) => v !== ""));
  assert(scaleId, "el instrumento debía tener una escala");
  await scaleOf(0).selectOption(scaleId);
  await instrumentOf(1).selectOption("");
  await group.screenshot({ path: join(ARTIFACTS, "operadores-instrumento.png") });

  step("estudiante: cada cronómetro preselecciona el cronómetro, con sus escalas");
  const timedRows = sPage.locator(`#measurement-fields .operator-quantity[data-quantity-id="${timed.id}"] .measurement-row--chrono`);
  assert((await timedRows.count()) === 2, "cada operador debía tener su cronómetro");
  for (let i = 0; i < 2; i++) {
    assert((await timedRows.nth(i).locator(".measure-instrument").inputValue()) !== "", `el operador ${i + 1} debía preseleccionar el cronómetro`);
    assert((await timedRows.nth(i).locator(".measure-scale option").count()) > 1, `el cronómetro del operador ${i + 1} debía traer sus escalas`);
  }

  step("estudiante: carga las lecturas y el borrador conserva el instrumento de cada operador");
  for (const [i, values] of [["1.20", "1.30"], ["1.25", "1.35"]].entries()) {
    const row = rows.nth(i);
    await row.locator(".add-replica").click();
    const inputs = row.locator(".measure-value");
    await inputs.nth(0).fill(values[0]);
    await inputs.nth(1).fill(values[1]);
  }
  await sPage.waitForFunction(
    (id) =>
      Object.keys(localStorage).some((k) =>
        k.startsWith("quantify-draft:") &&
        JSON.parse(localStorage.getItem(k)).measurements?.some(
          (m) => m.quantity_id === id && m.operator_instruments?.[0]?.scale_id && m.operator_replicas?.[1]?.length === 2,
        ),
      ),
    t.id,
  );
  await sPage.reload();
  await sPage.waitForSelector("#app-shell:not(.hidden)");
  await sPage.click(`#practice-nav-children .nav-child:has-text("${NAME}")`);
  await group.waitFor();
  assert((await instrumentOf(0).inputValue()) === instrumentId, "el borrador debía restaurar el instrumento del operador 1");
  assert((await scaleOf(0).inputValue()) === scaleId, "el borrador debía restaurar la escala del operador 1");
  assert((await instrumentOf(1).inputValue()) === "", "el operador 2 debía seguir sin instrumento");

  step("estudiante: entrega y solo el operador con instrumento suma su incertidumbre");
  await sPage.selectOption("#subgroup-select", "1");
  await sPage.waitForLoadState("networkidle");
  await sPage.click("#submit-button");
  await sPage.waitForSelector('#submit-status:has-text("Entrega guardada")', { timeout: 15_000 });

  const [submission] = (await getJson(page, "/api/submissions")).filter((s) => s.practice_id === ID);
  assert(submission, "la entrega debía estar en la lista del docente");
  const detail = await getJson(page, `/api/submissions/${submission.id}`);
  const dets = detail.analysis.determinations;
  assert(dets?.length === 2, `debía haber dos operadores, hay ${dets?.length}`);
  const [first, second] = dets.map((d) => d.quantities.find((x) => x.symbol === "t"));
  assert(first.scale_id === scaleId && first.result.u_b > 0, `Operador 1: la escala debía llegar al cálculo (vi ${first.scale_id}, u_b ${first.result.u_b})`);
  assert(second.scale_id === null && second.result.u_b === 0, `Operador 2: sin instrumento no debía sumar tipo B (vi ${second.scale_id}, u_b ${second.result.u_b})`);

  step("docente: crea un instrumento con una escala de apreciación y otra de resolución, y una práctica que las usa");
  const COURSE = "fisica-experimental-i-2026";
  const OWN_NAME = "Apreciación por operador";
  const OWN_ID = "apreciacion-por-operador";
  const ownBase = `/api/practices/${OWN_ID}`;
  const clock = await apiPost(page, "/api/instruments", { course_id: COURSE, name: "Reloj de aguja", kind: "analogico", quantity: "tiempo", unit: "s" });
  const addScale = (label, b_model) =>
    apiPost(page, `/api/instruments/${clock.id}/scales`, { label, step: 0.2, appreciation: 0.2, b_model, unit: "s" });
  const fine = await addScale("Aguja", "apreciacion");
  const digital = await addScale("Visor", "resolucion");
  await apiPost(page, "/api/practices", { name: OWN_NAME, analysis_kind: "estadistico" });
  const display = (value) =>
    apiPost(page, `${ownBase}/determinations`, { determinations: { count: 2, label: "Operador", average: false, display: value } });
  await display("bloques");
  const addQuantity = (symbol, name, input_widget, optional) =>
    apiPost(page, `${ownBase}/quantities`, { symbol, name, unit: "s", repeated: true, quantity: "tiempo", input_widget, optional, per_determination: true });
  const own = await addQuantity("t", "Tiempo", "teclado", false);
  const ownTimed = await addQuantity("T", "Periodo", "cronometro", true);
  await apiPost(page, `${ownBase}/results`, { symbol: "y", name: "Salida", unit: "s", formula: "t", is_final: true });
  await apiPost(page, `${ownBase}/status`, { status: "publicada" });
  await apiPost(page, `/api/academic/courses/${COURSE}/practices`, { practice_id: OWN_ID });

  step("estudiante: cada operador con una escala de apreciación ve su campo, también en el cronómetro");
  const ownGroup = (p, id = own.id) => p.locator(`#measurement-fields .operator-quantity[data-quantity-id="${id}"]`);
  const block = (i, p = sPage) => ownGroup(p).locator(".measurement-row").nth(i);
  const field = (i, p = sPage) => block(i, p).locator(".measure-appreciation");
  const shown = (i, p = sPage) => field(i, p).inputValue();
  const pick = async (row, scale) => {
    await row.locator(".measure-instrument").selectOption(clock.id);
    await row.locator(".measure-scale").selectOption(scale.id);
  };
  const openOwn = async () => {
    await sPage.reload();
    await sPage.waitForSelector("#app-shell:not(.hidden)");
    await sPage.click(`#practice-nav-children .nav-child:has-text("${OWN_NAME}")`);
  };
  const reopen = async () => {
    await openOwn();
    await ownGroup(sPage).waitFor({ state: "attached" });
    await sPage.waitForLoadState("networkidle");
  };
  await reopen();
  for (const i of [0, 1]) {
    await pick(block(i), fine);
    assert((await shown(i)) === "0.2", `el operador ${i + 1} debía ver la apreciación de la escala, vi "${await shown(i)}"`);
  }
  const chrono = ownGroup(sPage, ownTimed.id).locator(".measurement-row--chrono").nth(1);
  await pick(chrono, fine);
  assert((await chrono.locator(".measure-appreciation").inputValue()) === "0.2", "el cronómetro debía ofrecer la apreciación");
  await pick(chrono, digital);
  assert((await chrono.locator(".measure-appreciation").count()) === 0, "con otra escala el cronómetro no debía pedir apreciación");
  for (const i of [0, 1]) await ownGroup(sPage, ownTimed.id).locator(".measure-instrument").nth(i).selectOption("");
  await pick(block(1), digital);
  assert((await field(1).count()) === 0, "con una escala de otro modelo el campo debía desaparecer");
  assert((await shown(0)) === "0.2", "el campo del operador 1 no debía cambiar");

  step("estudiante: cambia solo la del operador 2, y vuelve al volver a la misma escala");
  await pick(block(1), fine);
  await field(1).fill("0.5");
  await pick(block(1), digital);
  await pick(block(1), fine);
  assert((await shown(1)) === "0.5", `el operador 2 debía conservar 0.5, vi "${await shown(1)}"`);
  assert((await shown(0)) === "0.2", `el operador 1 no debía cambiar, vi "${await shown(0)}"`);
  for (const width of [1366, 900]) {
    await sPage.setViewportSize({ width, height: 768 });
    const fits = await field(1).evaluate((el) => {
      const outer = el.closest(".measurement-row").getBoundingClientRect();
      return [el, el.closest("label")].every((x) => x.getBoundingClientRect().right <= outer.right);
    });
    assert(fits, `a ${width} px el campo no debía salirse del bloque`);
    await sPage.screenshot({ path: join(ARTIFACTS, `operadores-apreciacion-${width}.png`), fullPage: true });
  }

  step("estudiante: al recargar, el borrador repone la apreciación del operador 2");
  for (const i of [0, 1]) await block(i).locator(".measure-value").first().fill(`1.${i + 2}`);
  await sPage.waitForFunction(
    (id) =>
      Object.keys(localStorage).some((k) =>
        k.startsWith("quantify-draft:") &&
        JSON.parse(localStorage.getItem(k)).measurements?.some(
          (m) => m.quantity_id === id && m.operator_instruments?.[1]?.appreciation === 0.5 && m.operator_replicas?.[1]?.length === 1,
        ),
      ),
    own.id,
  );
  await reopen();
  assert((await shown(1)) === "0.5", `el borrador debía reponer 0.5, vi "${await shown(1)}"`);
  assert((await shown(0)) === "0.2", `el operador 1 debía seguir con la de la escala, vi "${await shown(0)}"`);

  step("estudiante: un 0 en el operador 2 frena la entrega y el campo queda a la vista, también con pestañas");
  const ownSubmissions = async () => (await getJson(page, "/api/submissions")).filter((s) => s.practice_id === OWN_ID);
  const rejectsZero = async () => {
    await sPage.selectOption("#subgroup-select", "1");
    await sPage.waitForLoadState("networkidle");
    await field(1).evaluate((el) => {
      el.value = "0";
      el.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await sPage.click("#submit-button");
    await field(1).waitFor({ state: "visible" });
    const message = await field(1).evaluate((el) => el.validationMessage);
    assert(message === "La apreciación tiene que ser un número mayor que 0.", `el navegador debía frenar el 0, vi "${message}"`);
    await sPage.waitForTimeout(500);
    assert((await ownSubmissions()).length === 0, "con apreciación 0 no debía guardarse la entrega");
    await field(1).fill("0.5");
    await sPage.waitForTimeout(500);
  };
  await rejectsZero();
  await display("pestanas");
  await apiPost(page, `${ownBase}/versions`, {});
  await reopen();
  assert((await field(0).isVisible()) && !(await field(1).isVisible()), "debía abrir en la pestaña del operador 1");
  await rejectsZero();
  assert(!(await field(0).isVisible()), "el formulario debía pasar a la pestaña del operador 2");

  step("estudiante: el aviso de la apreciación perdida del operador 2 sigue al recargar, aunque su pestaña no se vea");
  const setFine = (unit, appreciation) =>
    apiPost(page, `/api/instruments/${clock.id}/scales/${fine.id}`, { label: "Aguja", step: appreciation, appreciation, b_model: "apreciacion", unit });
  const ownDraft = (i, key, value) =>
    sPage.waitForFunction(
      ([id, i, key, value]) =>
        Object.keys(localStorage).some((k) => {
          if (!k.startsWith("quantify-draft:")) return false;
          const m = JSON.parse(localStorage.getItem(k)).measurements?.find((x) => x.quantity_id === id);
          return String(key === "reading" ? m?.operator_replicas?.[i]?.[0] : m?.operator_instruments?.[i]?.[key]) === value;
        }),
      [own.id, i, key, value],
    );
  const lost = sPage.locator("#measurement-fields .warnings", { hasText: "Tu apreciación anterior (0,5 s) no se recuperó" });
  const secondTab = () => sPage.locator("#measurement-fields [data-det-tabs] .part-tab").nth(1).click();
  await setFine("ms", 300);
  await reopen();
  assert((await lost.count()) === 1 && !(await lost.isVisible()), "el aviso debía quedar en la pestaña del operador 2");
  for (const reading of ["1.25", "1.2"]) {
    await block(0).locator(".measure-value").first().fill(reading);
    await ownDraft(0, "reading", reading);
    await reopen();
    assert((await lost.count()) === 1, "el aviso debía seguir después de guardar el borrador y recargar");
  }
  const toSend = await sPage.evaluate(() => import("/forms.js").then((m) => m.collectMeasurements()));
  assert(!JSON.stringify(toSend).includes("lost_appreciation"), `lo que se entrega no debía cambiar, vi ${JSON.stringify(toSend)}`);
  await secondTab();
  assert(await block(1).locator(".warnings").isVisible(), "el aviso debía verse en el bloque del operador 2");
  await field(1).fill("400");
  await field(1).blur();
  assert((await lost.count()) === 0, "al cambiar la apreciación debía irse el aviso");
  await ownDraft(1, "appreciation", "400");
  await reopen();
  assert((await lost.count()) === 0, "después de cambiarla el aviso no debía volver");
  assert((await shown(1)) === "400", `debía volver 400, vi "${await shown(1)}"`);
  await setFine("s", 0.2);
  await reopen();
  await secondTab();
  await field(1).fill("0.5");
  await sPage.selectOption("#subgroup-select", "1");
  await sPage.waitForLoadState("networkidle");

  step("estudiante: entrega, y la apreciación ingresada va solo en el operador 2");
  const [request] = await Promise.all([
    sPage.waitForRequest((r) => r.url().endsWith("/api/submissions/form")),
    sPage.click("#submit-button"),
  ]);
  await sPage.waitForSelector('#submit-status:has-text("Entrega guardada")', { timeout: 15_000 });
  const sent = request.postDataJSON().measurements.find((m) => m.quantity_id === own.id).operator_instruments;
  assert(
    JSON.stringify(sent.map((o) => [o.appreciation, o.appreciation_unit])) === '[[null,null],[0.5,"s"]]',
    `solo el operador 2 debía mandar apreciación: ${JSON.stringify(sent)}`,
  );
  assert(!request.postData().includes("lost_appreciation"), "la entrega no debía llevar el aviso");
  const [ownSubmission] = await ownSubmissions();
  const ownDetail = () => getJson(page, `/api/submissions/${ownSubmission.id}`);
  const before = await ownDetail();
  const uB = before.analysis.determinations.map((d) => d.quantities.find((q) => q.symbol === "t").result.u_b);
  assert(
    [0.2, 0.5].every((a, i) => Math.abs(uB[i] - a / Math.sqrt(6)) < 1e-12),
    `cada operador debía usar su apreciación, vi ${uB}`,
  );
  await page.evaluate((id) => import("/submissions.js").then((mod) => mod.openSubmissionWorkspace(id)), ownSubmission.id);
  await page.waitForSelector("text=apreciación ingresada 0,5");
  const marked = await page
    .locator("#submission-workspace .operator-result")
    .evaluateAll((blocks) => blocks.map((b) => b.textContent.includes("apreciación ingresada")));
  assert(marked.join() === "false,true", `solo la tabla del operador 2 debía decirlo: ${marked}`);
  const inPdf = await page.evaluate(async () => {
    const { domToPdf } = await import("/pdf.js");
    return JSON.stringify(await domToPdf(document.querySelector("#submission-workspace"))).split("apreciación ingresada").length - 1;
  });
  assert(inPdf === 1, `el PDF debía decirlo una sola vez, vi ${inPdf}`);

  step("estudiante: al editar, cada operador recupera lo suyo y guardar sin tocar nada no cambia el análisis");
  await openOwn();
  await sPage.click(".view-existing-btn");
  await sPage.click(".edit-submission-btn");
  await field(0).waitFor();
  await sPage.waitForLoadState("networkidle");
  assert((await shown(1)) === "0.5", `al editar el operador 2 debía recuperar 0.5, vi "${await shown(1)}"`);
  assert((await shown(0)) === "0.2", `al editar el operador 1 debía ver la de la escala, vi "${await shown(0)}"`);
  assert((await sPage.locator("#measurement-fields .warnings").count()) === 0, "sin cambios en la escala no debía haber avisos");
  const [saving] = await Promise.all([
    sPage.waitForResponse((r) => r.url().endsWith(`/api/submissions/${ownSubmission.id}/edit`)),
    sPage.click("#submit-button"),
  ]);
  assert(saving.ok(), `guardar sin cambios debía andar: ${saving.status()}`);
  await sPage.waitForSelector(`.toast:has-text("Cambios guardados")`);
  assert(
    JSON.stringify((await ownDetail()).analysis) === JSON.stringify(before.analysis),
    "guardar sin tocar nada no debía cambiar el análisis",
  );

  step("docente: los datos de ejemplo conservan la apreciación del operador 2");
  await openPractice(page, OWN_ID);
  await page.click("[data-practice-try-draft]");
  await page.waitForSelector("#draft-preview-fill:not([disabled])");
  for (const i of [0, 1]) {
    if (i) await page.click('#measurement-fields [data-det-tabs] .part-tab >> nth=1');
    await pick(block(i, page), fine);
  }
  await field(1, page).fill("0.7");
  await page.click("#draft-preview-fill");
  assert((await block(1, page).locator(".measure-value").first().inputValue()) !== "", "debía cargar los datos de ejemplo");
  assert((await shown(1, page)) === "0.7", `debía conservar 0.7, vi "${await shown(1, page)}"`);
  assert((await shown(0, page)) === "0.2", `el operador 1 debía seguir con la de la escala, vi "${await shown(0, page)}"`);
});
