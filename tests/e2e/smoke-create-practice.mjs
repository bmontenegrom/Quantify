
import { STUDENT, TEACHER, assert, assignSection, fillAndSubmit, openAddForm, step, waitForStatus, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8163";
const NAME = "Péndulo de prueba";
const ID = "pendulo-de-prueba";

async function buildFormulaWithHelp(page, expected) {
  const form = page.locator("#new-result-form");
  const input = form.locator('[name="formula"]');
  const chip = (text) => form.locator(`.formula-help [data-insert="${text}"]`);
  await form.locator(".formula-help summary").click();
  await input.fill("");
  await chip("math::sqrt()").click();
  await page.keyboard.type("L");
  assert((await input.inputValue()) === "math::sqrt(L)", "la función debía dejar el cursor entre paréntesis");
  await input.evaluate((el) => {
    el.setSelectionRange(0, 0);
    el.blur();
  });
  await chip("T").click();
  assert((await input.inputValue()) === "math::sqrt(L)T", "sin foco en la fórmula, el botón debía agregar al final");
  await input.fill("math::sqrt()");
  await input.evaluate((el) => el.setSelectionRange(11, 11));
  await chip("L").focus();
  await page.keyboard.press("Enter");
  assert((await input.inputValue()) === "math::sqrt(L)", "con teclado, el botón debía insertar donde estaba el cursor");
  await input.fill("4*");
  await chip("pi").click();
  await page.keyboard.type("^2*");
  await chip("L").click();
  await page.keyboard.type("/");
  await chip("T").click();
  await page.keyboard.type("^2");
  const value = await input.inputValue();
  assert(value === expected, `la fórmula armada con la ayuda debía ser ${expected} (quedó ${value})`);
}

await withE2E({ port: PORT, dbName: "quantify-create-practice.db" }, async ({ login }) => {
  step("docente: crea la práctica en borrador");
  const { page } = await login(TEACHER, "docente");
  page.on("dialog", (dialog) => dialog.accept());
  await page.click('.tab.teacher-only[data-view="practices"]');
  await page.click('details[data-add-panel="practice"] > summary');
  await fillAndSubmit(page, "#new-practice-form", { name: NAME, description: "Prueba E2E" });
  await page.click("#practice-workspace [data-guide-exit]");
  await page.waitForSelector("#practice-workspace .practice-state--borrador");

  step("docente: el panel lista lo que falta y lleva a donde se arregla");
  const problem = page.locator("#practice-problems [data-problem]", { hasText: "magnitudes de entrada" });
  await problem.waitFor();
  assert(
    !(await page.locator('details[data-add-panel="quantity"]').evaluate((d) => d.open)),
    "el alta de magnitudes debía empezar cerrada",
  );
  await problem.click();
  assert(
    await page.locator('details[data-add-panel="quantity"]').evaluate((d) => d.open),
    "el problema debía abrir el alta de magnitudes",
  );

  step("docente: el rol muestra solo sus campos; en una práctica estadística no hay roles de serie");
  const quantityForm = page.locator("#new-quantity-form");
  const role = quantityForm.locator('[name="role"]');
  const shown = (name) => quantityForm.locator(`[name="${name}"]`).isVisible();
  const roles = await role.locator("option").evaluateAll((os) => os.map((o) => o.value));
  assert(!roles.includes("serie") && roles.includes("replicas"), `roles de una práctica estadística: ${roles}`);
  assert(!(await shown("replicas_per_point")) && !(await shown("slot_count")), "con réplicas: sin ranuras ni réplicas por punto");
  await role.selectOption("catedra");
  assert(await shown("slot_count"), "un dato de cátedra admite ranuras");
  await role.selectOption("replicas");

  step("docente: agrega L (dato con valor fijo) y T (réplicas)");
  await openAddForm(page, "#new-quantity-form");
  await page.locator('#magnitudes-list option[value="voltaje"]').waitFor({ state: "attached" });
  await fillAndSubmit(
    page,
    "#new-quantity-form",
    { symbol: "L", name: "Largo", unit: "m", quantity: "Distancia", role: "catedra", default_value: "1", default_u: "0.002" },
    { fixed: true },
  );
  await waitForStatus(page, "Magnitud agregada");
  await page.locator('#practice-workspace tr:has(code:text-is("L")) td', { hasText: /^longitud$/ }).waitFor();
  await openAddForm(page, "#new-quantity-form");
  await fillAndSubmit(page, "#new-quantity-form", { symbol: "T", name: "Periodo", unit: "s" });
  await waitForStatus(page, "Magnitud agregada");
  await problem.waitFor({ state: "detached" });
  await page.locator("#practice-problems [data-problem]", { hasText: "mensurandos" }).waitFor();

  step("docente: renombrar una magnitud y vaciar su símbolo a mostrar lo borra");
  const row = (symbol) => `#practice-workspace tr:has(code:text-is("${symbol}"))`;
  await page.waitForSelector(row("T"));
  await openAddForm(page, "#new-quantity-form");
  await fillAndSubmit(page, "#new-quantity-form", { symbol: "D", display_symbol: "D_x", name: "Prueba", unit: "div" });
  await page.waitForSelector(row("D"));
  await page.locator(".practice-warnings [data-problem]", { hasText: 'la magnitud D: la unidad "div" no se reconoce' }).waitFor();
  const hints = await page.evaluate(() =>
    Object.fromEntries([...document.querySelectorAll("#practice-workspace tr")].map((tr) =>
      [tr.querySelector("code")?.textContent, tr.querySelector(".input-units-hint")?.title ?? ""])));
  assert(hints.L?.includes("cm") && hints.D === "", `L debía mostrar sus unidades de carga y D ninguna: ${JSON.stringify(hints)}`);
  const displaySymbols = () =>
    page.evaluate(async (id) => (await (await fetch(`/api/practices/${id}/definition`)).json()).display_symbols, ID);
  const created = await displaySymbols();
  assert(created?.D === "D_x", `D debía guardar su símbolo a mostrar: ${JSON.stringify(created)}`);
  await page.locator(`${row("D")} [data-edit-quantity]`).click();
  await fillAndSubmit(page, "#edit-quantity-form", { symbol: "E", display_symbol: "" });
  await page.waitForSelector(row("E"));
  const afterRename = await displaySymbols();
  assert(!afterRename.D && !afterRename.E, `el símbolo a mostrar debía borrarse: ${JSON.stringify(afterRename)}`);
  await page.locator(`${row("E")} [data-delete-quantity]`).click();
  await page.waitForSelector(row("E"), { state: "detached" });
  await page.locator(".practice-warnings").waitFor({ state: "detached" });

  step("docente: N_A desde el catálogo queda como constante fija");
  await openAddForm(page, "#new-quantity-form");
  const picker = page.locator("#new-quantity-form [data-constant-picker]");
  const nA = picker.locator("option", { hasText: /^N_A —/ });
  await nA.waitFor({ state: "attached" });
  await picker.selectOption(await nA.getAttribute("value"));
  await page.locator('#new-quantity-form button[type="submit"]').click();
  await page.locator(`${row("N_A")} td`, { hasText: "Constante · fijo" }).waitFor();
  await page.locator(`${row("N_A")} [data-delete-quantity]`).click();
  await page.waitForSelector(row("N_A"), { state: "detached" });

  step("docente: dos partes con sus secciones; L sin sección (compartida) y T en la segunda");
  for (const title of ["Parte A", "Parte B"]) {
    await openAddForm(page, "#new-part-form");
    await fillAndSubmit(page, "#new-part-form", { title, help_text: `Ayuda de ${title}` });
    await page.waitForSelector(`#practice-workspace input[aria-label="Título de la parte"][value="${title}"]`);
  }
  for (const [title, part] of [["Seccion A", "Parte A"], ["Seccion B", "Parte B"], ["Seccion R", "Parte B"]]) {
    await openAddForm(page, "#new-section-form");
    await page.locator('#new-section-form [name="title"]').fill(title);
    await page.locator('#new-section-form [name="help_text"]').fill(`Ayuda de ${title}`);
    await page.locator('#new-section-form [name="part_id"]').selectOption({ label: part });
    await page.locator('#new-section-form button[type="submit"]').click();
    await page.waitForSelector(`#practice-workspace input[aria-label="Título de la sección"][value="${title}"]`);
  }
  await assignSection(page, "quantities", "T", "Parte B — Seccion B");

  step("docente: publicar sin mensurandos se rechaza");
  await page.click('[data-practice-status="publicada"]');
  await waitForStatus(page, "no tiene mensurandos");

  step("docente: agrega g y Lr, los ubica en sus partes y publica");
  for (const [symbol, name, formula, section] of [
    ["g", "Gravedad", "4*pi^2*L/T^2", "Parte B — Seccion R"],
    ["Lr", "Largo informado", "L", "Parte A — Seccion A"],
  ]) {
    await openAddForm(page, "#new-result-form");
    await page.locator('#new-result-form [name="section_id"]').selectOption({ label: section });
    if (symbol === "g") await buildFormulaWithHelp(page, formula);
    await fillAndSubmit(
      page,
      "#new-result-form",
      symbol === "g" ? { symbol, name, unit: "m/s2" } : { symbol, name, unit: "m", formula },
      { is_final: true },
    );
    await waitForStatus(page, "Mensurando agregado");
    await page.waitForSelector(`#practice-workspace tr:has(code:text-is("${symbol}")) [data-section-select="results"]`);
  }

  step("docente: una fórmula que no da su unidad avisa, pero no impide publicar");
  await openAddForm(page, "#new-result-form");
  await page.locator('#new-result-form [name="section_id"]').selectOption({ label: "Parte A — Seccion A" });
  await fillAndSubmit(page, "#new-result-form", { symbol: "Lw", name: "Largo mal", unit: "s", formula: "L" });
  await waitForStatus(page, "Mensurando agregado");
  await page
    .locator(".practice-warnings [data-problem]", { hasText: "el mensurando Lw: la fórmula da m y la unidad declarada (s) es s." })
    .waitFor();
  await page.click('[data-practice-status="publicada"]');
  await page.waitForSelector("#practice-workspace .practice-state--publicada");
  await page.waitForSelector('#practice-workspace .practice-lifecycle:has-text("Versión 1")');

  step("docente: duplica y elimina la copia");
  await page.click("#practice-workspace-back");
  await page.click(`[data-practice-duplicate][data-practice-id="${ID}"]`);
  await page.waitForSelector("#practice-workspace .practice-state--borrador");
  assert(
    ((await page.locator("#practice-workspace h3").first().textContent()) ?? "").includes(`Copia de ${NAME}`),
    "la copia debía llamarse 'Copia de …'",
  );
  await page.click("[data-practice-delete]");
  await page.waitForSelector("#practice-catalog [data-practice-open]");
  const copies = await page.locator(`[data-practice-open][data-practice-id="copia-de-${ID}"]`).count();
  assert(copies === 0, "la copia eliminada no debía seguir en el catálogo");

  step("docente: la habilita en el curso");
  await page.click('.tab.teacher-only[data-view="courses"]');
  await page.click("[data-course-open]");
  await page.selectOption('#course-practice-form select[name="practice_id"]', ID);
  await page.click('#course-practice-form button[type="submit"]');
  await page.waitForSelector(`[data-disable-practice][data-practice-id="${ID}"]`);

  step("estudiante: la ve en el menú y la entrega");
  const { page: sPage } = await login(STUDENT, "estudiante");
  await sPage.click(`#practice-nav-children .nav-child:has-text("${NAME}")`);
  await sPage.waitForSelector("#measurement-fields .measurement-row");
  await sPage.selectOption("#subgroup-select", "1");
  await sPage.waitForLoadState("networkidle");
  const tabs = sPage.locator("#practice-part-tabs .part-tab");
  await tabs.nth(1).waitFor();
  assert((await tabs.count()) === 2, "la práctica debía mostrar las dos pestañas");
  assert((await sPage.locator("#practica-subtitle").textContent()) === "Prueba E2E", "debajo del título va la descripción");
  const help = (text) => sPage.locator(`#measurement-fields .form-help:text-is("${text}")`);
  const given = sPage.locator(".measurement-row--given").first();
  const measured = sPage.locator('#measurement-fields .measurement-row:not(.measurement-row--given):not([data-final-result])').first();
  await tabs.nth(0).click();
  assert((await given.isVisible()) && !(await measured.isVisible()), "la parte A debía mostrar L y ocultar T");
  assert(
    (await help("Ayuda de Parte A").isVisible()) && !(await help("Ayuda de Parte B").isVisible()),
    "la parte A debía mostrar solo su ayuda",
  );
  assert((await given.locator("input").count()) === 0, "un dato fijo no debía tener campos para cargar");
  assert((await given.locator(".fixed-given").textContent()).startsWith("1,000 ± 0,002"), "el dato fijo debía mostrar valor ± U");
  await tabs.nth(1).click();
  assert((await given.isVisible()) && (await measured.isVisible()), "la parte B debía mostrar T y también L, que es compartida");
  assert(await help("Ayuda de Seccion B").isVisible(), "la sección B debía mostrar su ayuda");
  await measured.locator(".measure-value").first().fill("2.006");
  const finalG = sPage.locator('[data-final-result="1"][data-symbol="g"]');
  assert(await finalG.isVisible(), "el resultado final g debía verse en la parte B");
  const finalSection = sPage.locator('.measurement-section:has([data-final-result="1"][data-symbol="g"]) .measurement-section-title');
  assert((await finalSection.textContent()) === "Seccion R", "g debía estar en su sección, con su título");
  await tabs.nth(0).click();
  assert(!(await finalG.isVisible()), "el resultado final g no debía verse en la parte A");
  await tabs.nth(1).click();
  await sPage.click("#submit-button");
  await sPage.waitForSelector('#submit-status:has-text("Entrega guardada")', { timeout: 15_000 });

  step("docente: la archiva y el estudiante deja de verla");
  await page.click('.tab.teacher-only[data-view="practices"]');
  await page.click(`[data-practice-open][data-practice-id="${ID}"]`);
  await page.waitForSelector("#practice-workspace .practice-state--publicada");
  await page.click('[data-practice-status="archivada"]');
  await page.waitForSelector("#practice-workspace .practice-state--archivada");
  await sPage.reload();
  await sPage.waitForSelector("#app-shell:not(.hidden)");
  await sPage.waitForSelector("#practice-nav-children .nav-child", { state: "attached" });
  const visible = await sPage.locator(`#practice-nav-children .nav-child:has-text("${NAME}")`).count();
  assert(visible === 0, "una práctica archivada no debía seguir en el menú del estudiante");

  step("docente: la archivada sigue en su curso, marcada, y la puede deshabilitar");
  await page.click('.tab.teacher-only[data-view="courses"]');
  await page.click("[data-course-open]");
  const archivedRow = page.locator(`tr:has([data-disable-practice][data-practice-id="${ID}"])`);
  await archivedRow.locator(".practice-state--archivada").waitFor();
  await archivedRow.locator("[data-disable-practice]").click();
  await page.waitForSelector(`[data-disable-practice][data-practice-id="${ID}"]`, { state: "detached" });

  step("estudiante: no puede leer un borrador por id; de una archivada, solo la definición");
  const draft = await page.evaluate(async (id) => {
    const me = await (await fetch("/api/auth/me")).json();
    const r = await fetch(`/api/practices/${id}/duplicate`, {
      method: "POST",
      headers: { "content-type": "application/json", "x-csrf-token": me.csrf_token },
      body: "{}",
    });
    return (await r.json()).id;
  }, ID);
  const statuses = await sPage.evaluate(
    async ({ archived, draft }) => {
      const me = await (await fetch("/api/auth/me")).json();
      const preview = (id) =>
        fetch(`/api/practices/${id}/analyze-preview`, {
          method: "POST",
          headers: { "content-type": "application/json", "x-csrf-token": me.csrf_token },
          body: JSON.stringify({ measurements: [] }),
        }).then((r) => r.status);
      return {
        draftDefinition: (await fetch(`/api/practices/${draft}/definition`)).status,
        draftPreview: await preview(draft),
        archivedDefinition: (await fetch(`/api/practices/${archived}/definition`)).status,
        archivedPreview: await preview(archived),
      };
    },
    { archived: ID, draft },
  );
  assert(
    statuses.draftDefinition === 404 && statuses.draftPreview === 404,
    `un borrador debía responder 404 al estudiante (${JSON.stringify(statuses)})`,
  );
  assert(
    statuses.archivedDefinition === 200 && statuses.archivedPreview === 404,
    `de una archivada el estudiante lee la definición pero no la vista previa (${JSON.stringify(statuses)})`,
  );

  step("serie sin datos compartidos: la tabla va solo en la pestaña de su parte");
  await page.evaluate(async () => {
    const me = await (await fetch("/api/auth/me")).json();
    const post = async (url, body) => {
      const r = await fetch(url, {
        method: "POST",
        headers: { "content-type": "application/json", "x-csrf-token": me.csrf_token },
        body: JSON.stringify(body),
      });
      if (!r.ok) throw new Error(`${url}: ${await r.text()}`);
      return r.json();
    };
    const practice = await post("/api/practices", { name: "Curva por partes", analysis_kind: "curva" });
    const base = `/api/practices/${practice.id}`;
    const qty = (symbol) => post(`${base}/quantities`, { symbol, name: symbol, unit: "", repeated: false, quantity: null });
    const r = await qty("R");
    const i = await qty("I");
    await post(`${base}/curves`, { x_formula: "R", y_formula: "I", x_log: false });
    const partA = await post(`${base}/parts`, { title: "Datos" });
    const partB = await post(`${base}/parts`, { title: "Serie" });
    const section = await post(`${base}/sections`, { title: "Barrido", part_id: partB.id });
    await post(`${base}/quantities/${r.id}/section`, { section_id: section.id });
    await post(`${base}/quantities/${i.id}/section`, { section_id: section.id });
    const summary = await post(`${base}/sections`, { title: "Resumen", part_id: partB.id });
    await post(`${base}/results`, { symbol: "Rm", name: "R maxima", unit: "", formula: "R_max", is_final: true, section_id: summary.id });
    const v = await post(`${base}/quantities`, { symbol: "V", name: "V", unit: "", repeated: false, quantity: null, per_point: false });
    const source = await post(`${base}/sections`, { title: "Fuente", part_id: partA.id });
    await post(`${base}/results`, { symbol: "Vm", name: "V fuente", unit: "", formula: "V", is_final: true, section_id: source.id });
    await post(`${base}/quantities/${v.id}/section`, { section_id: source.id });
    await post(`${base}/status`, { status: "publicada" });
    const { courses } = await (await fetch("/api/academic/context")).json();
    await post(`/api/academic/courses/${courses[0].id}/practices`, { practice_id: practice.id });
  });
  await sPage.reload();
  await sPage.waitForSelector("#app-shell:not(.hidden)");
  await sPage.click('#practice-nav-children .nav-child:has-text("Curva por partes")');
  await sPage.waitForSelector("#measurement-fields .series-table", { state: "attached" });
  await sPage.waitForLoadState("networkidle");
  const seriesTabs = sPage.locator("#practice-part-tabs .part-tab");
  const table = sPage.locator("#measurement-fields .series-table");
  await seriesTabs.nth(0).click();
  assert(!(await table.isVisible()), "la serie no debía verse en la pestaña Datos");
  const rmTitle = sPage.locator('.measurement-section:has([data-final-result="1"][data-symbol="Rm"]) .measurement-section-title');
  assert((await rmTitle.textContent()) === "Resumen", "Rm debía verse bajo su sección Resumen");
  const vmTitle = sPage.locator('.measurement-section:has([data-final-result="1"][data-symbol="Vm"]) h4');
  assert((await vmTitle.textContent()) === "Fuente", "Vm debía verse bajo su sección Fuente, junto a V");
  await seriesTabs.nth(1).click();
  assert(await table.isVisible(), "la serie debía verse en la pestaña Serie");
  const visibleFinals = await sPage.locator("#measurement-fields .final-results-section:visible").count();
  assert(visibleFinals === 0, "la pestaña Serie no debía mostrar un bloque de resultado final vacío");
});
