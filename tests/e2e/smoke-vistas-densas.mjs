import { TEACHER, apiPost, assert, openPractice, step, waitForStatus, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8223";
const COURSE = "fisica-experimental-i-2026";
const ID = "vistas-densas";
const fold = (key) => `[data-fold="practice:${ID}:${key}"]`;
const isOpen = (page, selector) => page.locator(selector).evaluate((d) => d.open);
const chips = (page) => page.locator(`${fold("quantity")} .quantity-table .role-chip`).allTextContents();

await withE2E({ port: PORT, dbName: "quantify-vistas-densas.db" }, async ({ login }) => {
  const { page } = await login(TEACHER, "docente");

  step("docente: práctica con magnitudes de distintos tipos");
  const base = `/api/practices/${ID}`;
  await apiPost(page, "/api/practices", { name: "Vistas densas", analysis_kind: "estadistico" });
  await apiPost(page, `${base}/quantities`, { symbol: "a", name: "Lado", unit: "m", repeated: true, quantity: "longitud" });
  await apiPost(page, `${base}/quantities`, { symbol: "g", name: "Gravedad", unit: "m/s^2", repeated: false, is_given: true, has_uncertainty: false });
  await apiPost(page, `${base}/quantities`, { symbol: "b", name: "Base", unit: "m", repeated: false, quantity: "longitud" });
  await apiPost(page, `${base}/results`, { symbol: "L", name: "Largo", unit: "m", formula: "2*a+b", is_final: true });
  await openPractice(page, ID);
  await page.waitForSelector(`${fold("quantity")} .quantity-table`);

  step("editor: secciones con contenido abiertas, vacías y Guías cerradas");
  assert(await isOpen(page, fold("quantity")), "Magnitudes de entrada debía arrancar abierta");
  assert(!(await isOpen(page, fold("files"))), "Guías debía arrancar cerrada");
  assert(!(await isOpen(page, fold("part"))), "Partes, vacía, debía arrancar cerrada");
  const count = await page.locator(`${fold("quantity")} > summary .count-badge`).textContent();
  assert(count.trim() === "3", `el resumen debía contar 3 magnitudes: ${count}`);

  step("editor: magnitudes en el orden real con chip por tipo; subir/bajar las reordena");
  const before = await chips(page);
  assert(JSON.stringify(before) === JSON.stringify(["Con réplicas", "Constante", "Medida única"]), `chips inesperados: ${JSON.stringify(before)}`);
  await page.click(`${fold("quantity")} tr:has(code:text-is("a")) [data-move][data-dir="down"]`);
  await page.waitForFunction(
    (sel) => document.querySelector(sel)?.textContent === "Constante",
    `${fold("quantity")} .quantity-table tbody tr:first-child .role-chip`,
  );
  const after = await chips(page);
  assert(JSON.stringify(after) === JSON.stringify(["Constante", "Con réplicas", "Medida única"]), `bajar no reordenó: ${JSON.stringify(after)}`);
  await page.click(`${fold("quantity")} tr:has(code:text-is("a")) [data-move][data-dir="up"]`);
  await page.waitForFunction(
    (sel) => document.querySelector(sel)?.textContent === "Con réplicas",
    `${fold("quantity")} .quantity-table tbody tr:first-child .role-chip`,
  );
  const restored = await chips(page);
  assert(JSON.stringify(restored) === JSON.stringify(before), `subir no restauró el orden: ${JSON.stringify(restored)}`);

  step("editor: lo que el usuario abre o cierra persiste tras guardar una magnitud");
  await page.click(`${fold("files")} > summary`);
  await page.click(`${fold("files:help")} > summary`);
  await page.click(`${fold("result")} > summary`);
  await page.click(`${fold("quantity")} tr:has(code:text-is("b")) [data-edit-quantity]`);
  const form = page.locator(`${fold("quantity")} [data-edit-quantity-form]`);
  await form.locator('input[name="name"]').fill("Base editada");
  await form.locator('button[type="submit"]').click();
  await page.waitForSelector(`${fold("quantity")} td:text-is("Base editada")`);
  assert(await isOpen(page, fold("quantity")), "Magnitudes debía seguir abierta tras guardar");
  assert(await isOpen(page, fold("files:help")), "la ayuda abierta debía seguir abierta");
  assert(await isOpen(page, fold("files")), "Guías abierta por el usuario debía seguir abierta");
  assert(!(await isOpen(page, fold("result"))), "Mensurandos cerrada por el usuario debía seguir cerrada");

  step("editor: guardar dentro de una sección abierta por defecto no la cierra (Ejes del ajuste)");
  const axesId = "vistas-densas-ejes";
  await apiPost(page, "/api/practices", { name: "Vistas densas ejes", analysis_kind: "regresion_lineal" });
  await apiPost(page, `/api/practices/${axesId}/quantities`, { symbol: "h", name: "Altura", unit: "m", repeated: false, per_point: true });
  await openPractice(page, axesId);
  const axes = `[data-fold="practice:${axesId}:axes"]`;
  await page.waitForSelector(`${axes} #practice-regression-form`, { state: "attached" });
  assert(await isOpen(page, axes), "Ejes sin fórmulas debía arrancar abierta");
  await page.fill('#practice-regression-form [name="x_formula"]', "h");
  await page.fill('#practice-regression-form [name="y_formula"]', "h");
  await page.click('#practice-regression-form button[type="submit"]');
  await waitForStatus(page, "Fórmulas de ajuste guardadas");
  assert(await isOpen(page, axes), "Ejes debía seguir abierta tras guardar las fórmulas");

  step("curso: secciones de gestión cerradas y «Referencias» desde la fila de la práctica");
  await apiPost(page, `${base}/status`, { status: "publicada" });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab.teacher-only[data-view="courses"]');
  await page.click(`[data-course-open][data-course-id="${COURSE}"]`);
  for (const id of ["staff", "group"]) {
    assert(!(await isOpen(page, `[data-fold="course:${COURSE}:${id}"]`)), `«${id}» debía arrancar cerrada`);
  }
  await page.selectOption('#course-practice-form select[name="practice_id"]', ID);
  await page.click('#course-practice-form button[type="submit"]');
  const toggle = page.locator(`[data-references-toggle][data-practice-id="${ID}"]`);
  await toggle.waitFor();
  const refRow = page.locator(`tr[data-references-row]:has([data-references][data-practice-id="${ID}"])`);
  assert(await refRow.evaluate((tr) => tr.hidden), "el panel de referencias debía arrancar cerrado");
  await toggle.click();
  await refRow.locator("tr[data-ref-row]").first().waitFor();
  assert((await toggle.getAttribute("aria-expanded")) === "true", "el botón debía marcar el panel abierto");
  const other = page.locator(`[data-references-toggle]:not([data-practice-id="${ID}"])`).first();
  assert(await other.count(), "el curso debía tener otra práctica habilitada");
  await other.click();
  await page.waitForFunction((id) => document.querySelector(`[data-references][data-practice-id="${id}"]`)?.closest("tr").hidden, ID);
  assert((await toggle.getAttribute("aria-expanded")) === "false", "abrir otra práctica debía cerrar la primera");
  assert((await other.getAttribute("aria-expanded")) === "true", "la otra práctica debía quedar abierta");
  assert((await page.locator("tr[data-references-row]:not([hidden])").count()) === 1, "debía haber un solo panel abierto");
  await other.click();
  await page.waitForFunction(() => !document.querySelector("tr[data-references-row]:not([hidden])"));

  step("entregas: una fila por entrega dentro de plegables por curso y grupo");
  await page.click('.tab.teacher-only[data-view="submissions"]');
  await page.waitForSelector("#submission-list .submission-row");
  const row = page.locator("#submission-list .submission-row").first();
  assert((await row.locator(".submission-row-practice").count()) === 1, "la fila debía mostrar la práctica");
  const height = await row.evaluate((el) => el.getBoundingClientRect().height);
  assert(height < 80, `la entrega debía ocupar una fila compacta (alto ${height})`);
  const courseFold = page.locator("#submission-list details.submission-group").first();
  assert(await courseFold.evaluate((d) => d.open), "el curso debía arrancar abierto");
  assert((await courseFold.locator("> summary").textContent()).includes("entrega"), "el plegable debía contar las entregas");
  await courseFold.locator("> summary").click();
  assert(!(await courseFold.evaluate((d) => d.open)), "el curso debía cerrarse");
  await courseFold.locator("> summary").click();
  const viewport = page.viewportSize();
  await page.setViewportSize({ width: 375, height: 800 });
  const mobileCols = await row.evaluate((el) => getComputedStyle(el).gridTemplateColumns.split(" ").length);
  assert(mobileCols === 2, `a 375 px la entrega debía pasar a dos columnas (tiene ${mobileCols})`);
  await page.setViewportSize(viewport);
  await row.click();
  await page.locator("#submission-detail-body h2, #submission-detail-body h3").first().waitFor();

  step("instrumentos: los del mismo equipo se agrupan y la búsqueda muestra el grupo entero");
  await page.click('.tab[data-view="instruments"]:visible');
  const group = page.locator('#instrument-catalog tr.instrument-group-row:has-text("Osciloscopio GW Instek GDS-1052-U")');
  await group.waitFor();
  assert((await group.textContent()).includes("3 magnitudes"), `el grupo debía decir 3 magnitudes: ${await group.textContent()}`);
  const search = page.locator("#instrument-catalog [data-table-search]");
  await search.fill("frecuencia");
  await page.waitForFunction(() => document.querySelectorAll("#instrument-catalog tr.instrument-sub-row").length === 3);
  const marked = await page.locator("#instrument-catalog tr.instrument-sub-row.table-match").allTextContents();
  assert(marked.length === 1 && marked[0].includes("frecuencia"), `solo la sub-fila de frecuencia debía marcarse: ${JSON.stringify(marked)}`);
  await search.fill("");

  step("grupos: «N integrantes» se despliega y la búsqueda por integrante dice quién coincide");
  await page.click('.tab.teacher-only[data-view="groups"]');
  const members = page.locator("#group-directory details.members-fold").first();
  await members.waitFor();
  assert(/^\d+ integrantes?$/.test((await members.locator("> summary").textContent()).trim()), "el resumen debía contar integrantes");
  assert(!(await members.evaluate((d) => d.open)), "la lista de integrantes debía arrancar cerrada");
  await members.locator("> summary").click();
  assert(await members.evaluate((d) => d.open), "la lista de integrantes debía abrirse");
  const pill = members.locator(".inline-pill").first();
  await pill.waitFor({ state: "visible" });
  const name = (await pill.innerText()).trim();
  assert(name, "debía verse el nombre de un integrante");
  await page.locator("#group-directory [data-table-search]").fill(name.split(" ")[0]);
  await page.waitForSelector(`#group-directory .submission-meta:has-text("coincide: ")`);
});
