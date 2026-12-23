import { STUDENT, addStudentToSecondGroup, apiPost, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8237";
const L_VALUE = '.measurement-row--given:has-text("Longitud") .measure-given-value';
const COMMENT = "#student-comment";

await withE2E({ port: PORT, dbName: "quantify-recarga-formulario.db" }, async ({ login }) => {
  const secondGroup = await addStudentToSecondGroup(login);
  const { page } = await login(STUDENT, "estudiante");
  await page.waitForLoadState("networkidle");

  let held = null;
  let fail = false;
  let pointResult = false;
  await page.route(/\/api\/practices\/[^/]+\/definition/, async (route) => {
    if (held) await held.promise;
    if (fail) await route.fulfill({ status: 500, contentType: "application/json", body: '{"error":"No se pudo cargar"}' });
    else if (pointResult) {
      const response = await route.fetch();
      await route.fulfill({ response, json: { ...(await response.json()), point_results: [{ symbol: "G" }] } });
    }
    else await route.continue();
  });
  const hold = () => (held = Promise.withResolvers());
  const release = async () => {
    held.resolve();
    held = null;
    await page.waitForFunction(() => !document.querySelector("#measurement-fields").inert);
  };
  const nav = (name) => page.click(`#practice-nav-children .nav-child:has-text("${name}")`);
  const loaded = () => page.waitForFunction(() => document.querySelector("#measurement-fields").dataset.practiceId);
  const openApp = async (name, selector) => {
    await page.waitForSelector("#app-shell:not(.hidden)");
    await nav(name);
    await page.waitForFunction((n) => document.querySelector("#practica-title").textContent.includes(n), name);
    await page.waitForSelector(selector);
    await loaded();
  };
  const inert = () =>
    page.evaluate((comment) => ["#measurement-fields", comment].map((s) => document.querySelector(s).inert), COMMENT);
  const typeAnd = (values, action) =>
    page.evaluate(
      ({ values, action }) => {
        for (const [selector, value] of values) {
          const el = [...document.querySelectorAll(".measurement-row--given")].find((r) => r.textContent.includes("Longitud"));
          const field = selector === "L" ? el.querySelector(".measure-given-value") : document.querySelector(selector);
          field.value = value;
          field.dispatchEvent(new Event("input", { bubbles: true }));
        }
        if (action.click) {
          [...document.querySelectorAll("#practice-nav-children .nav-child")].find((b) => b.textContent.includes(action.click)).click();
        } else {
          const select = document.querySelector("#group-select");
          select.value = action.group;
          select.dispatchEvent(new Event("change", { bubbles: true }));
        }
      },
      { values, action },
    );
  const expect = async (length, comment, when) => {
    const seen = [await page.inputValue(L_VALUE), await page.inputValue(COMMENT)];
    assert(seen[0] === length && seen[1] === comment, `${when}: debía ver ${length} y "${comment}", vi ${JSON.stringify(seen)}`);
  };

  step("estudiante: volver a elegir la práctica apenas escribe no pierde nada");
  await nav("Tratamiento estad");
  await page.waitForSelector(L_VALUE);
  await loaded();
  hold();
  await typeAnd([["L", "111"], [COMMENT, "uno"]], { click: "Tratamiento estad" });
  await page.waitForFunction(() => !document.querySelector("#measurement-fields").dataset.practiceId);

  step("estudiante: mientras carga no se puede escribir ni entregar");
  assert((await inert()).every(Boolean), `el formulario debía estar bloqueado: ${await inert()}`);
  const clickSubmit = async () => {
    await page.locator("#submit-button").scrollIntoViewIfNeeded();
    const box = await page.locator("#submit-button").boundingBox();
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    return page.evaluate(() => window.submitClicks);
  };
  await page.evaluate(() => {
    window.submitClicks = 0;
    document.querySelector("#submit-button").addEventListener("click", () => (window.submitClicks += 1));
  });
  assert((await clickSubmit()) === 0, "mientras carga, Entregar no debía responder");
  await release();
  assert(!(await inert()).some(Boolean), "al terminar de cargar debía poder escribirse");
  assert((await clickSubmit()) === 1, "al terminar de cargar, Entregar debía responder");
  await expect("111", "uno", "al recargar la misma práctica");

  step("estudiante: pasar a otra práctica guarda lo escrito en la que deja");
  await typeAnd([["L", "222"], [COMMENT, "dos"]], { click: "Relajacion Exponencial" });
  await page.waitForSelector(".series-table", { state: "attached" });
  await loaded();
  assert((await page.inputValue(COMMENT)) === "", "la otra práctica no debía recibir el comentario");
  await nav("Tratamiento estad");
  await page.waitForSelector(L_VALUE);
  await loaded();
  await expect("222", "dos", "al volver de otra práctica");

  step("estudiante: cambiar de grupo guarda lo escrito en el grupo que deja");
  const first = await page.inputValue("#group-select");
  const second = await page.locator("#group-select option").evaluateAll((os, id) => os.find((o) => o.value !== id).value, first);
  hold();
  await typeAnd([["L", "333"], [COMMENT, "tres"]], { group: second });
  await page.waitForFunction(() => !document.querySelector("#measurement-fields").dataset.practiceId);
  assert((await inert()).every(Boolean), "al cambiar de grupo el formulario debía estar bloqueado");
  await release();
  assert((await page.inputValue(COMMENT)) === "", "el otro grupo no debía recibir el comentario");
  await page.selectOption("#group-select", first);
  await loaded();
  await expect("333", "tres", "al volver al primer grupo");

  step("estudiante: la barra espaciadora no marca el cronómetro mientras carga y las marcas previas siguen");
  const chrono = page.locator("#measurement-fields .chrono-widget").first();
  const marks = async () => parseInt(await chrono.locator(".chrono-count").textContent(), 10);
  const space = () =>
    page.evaluate(() => {
      document.activeElement?.blur();
      document.body.dispatchEvent(new KeyboardEvent("keydown", { code: "Space", key: " ", bubbles: true, cancelable: true }));
    });
  await chrono.locator(".chrono-start").click();
  await space();
  await space();
  assert((await marks()) === 2, `antes de recargar debía haber 2 marcas, vi ${await marks()}`);
  hold();
  await nav("Tratamiento estad");
  await page.waitForFunction(() => !document.querySelector("#measurement-fields").dataset.practiceId);
  await space();
  assert((await marks()) === 2, `mientras carga la barra no debía marcar, vi ${await marks()}`);
  await release();
  assert((await marks()) === 2, `al terminar de cargar debían seguir las 2 marcas, vi ${await marks()}`);

  step("estudiante: si la carga falla, se desbloquea y el borrador sigue");
  fail = true;
  hold();
  await typeAnd([["L", "444"], [COMMENT, "cuatro"]], { click: "Tratamiento estad" });
  await page.waitForFunction(() => !document.querySelector("#measurement-fields").dataset.practiceId);
  await release();
  assert((await inert()).join() === "false,true", `después del error solo debía quedar bloqueado el comentario: ${await inert()}`);
  fail = false;
  await nav("Tratamiento estad");
  await page.waitForSelector(L_VALUE);
  await loaded();
  await expect("444", "cuatro", "después de un error de carga");
  assert(!(await inert()).some(Boolean), "al cargar bien, el comentario debía desbloquearse");

  step("estudiante: lo escrito justo antes de recargar la página no se pierde");
  await page.evaluate((selector) => {
    const field = document.querySelector(selector);
    field.value = "cinco";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    location.reload();
  }, COMMENT);
  await page.waitForEvent("load");
  await openApp("Tratamiento estad", L_VALUE);
  await expect("444", "cinco", "después de recargar la página");

  step("estudiante: la U de un resultado final sin valor vuelve y no se entrega");
  const finalRow = page.locator('[data-final-result="1"]:has(.final-result-u)').first();
  await finalRow.locator(".final-result-u").fill("0.03");
  await page.waitForTimeout(500);
  await page.reload();
  await openApp("Tratamiento estad", L_VALUE);
  const finalSeen = [await finalRow.locator(".final-result-value").inputValue(), await finalRow.locator(".final-result-u").inputValue()];
  assert(finalSeen.join() === ",0.03", `debía volver solo la U, vi ${JSON.stringify(finalSeen)}`);
  const submittedResults = await page.evaluate(() => import("/forms.js").then((m) => m.collectFinalResults()));
  assert(submittedResults.length === 0, `la U sin valor no debía entregarse, vi ${JSON.stringify(submittedResults)}`);

  step("estudiante: si al cambiar de subgrupo aparece un informe, no pierde lo escrito");
  const answer = Promise.withResolvers();
  const existing = /\/api\/submissions\/existing/;
  await page.route(existing, async (route) => {
    await answer.promise;
    await route.fulfill({ json: { submission_id: "otro", is_member: false, can_accept: false, late: null } });
  });
  await page.selectOption("#subgroup-select", "1");
  await page.evaluate((selector) => {
    const field = document.querySelector(selector);
    field.value = "seis";
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }, COMMENT);
  answer.resolve();
  await page.waitForSelector("#measurement-fields .edit-banner");
  assert((await inert()).join() === "false,true", `con el aviso el comentario debía quedar bloqueado: ${await inert()}`);
  await page.unroute(existing);
  await page.selectOption("#subgroup-select", "2");
  await page.waitForSelector(L_VALUE);
  await loaded();
  await expect("444", "seis", "después del aviso de informe existente");
  assert(!(await inert()).some(Boolean), "al volver el formulario, el comentario debía desbloquearse");

  step("estudiante: la tabla de puntos conserva las filas incompletas en su lugar");
  pointResult = true;
  await nav("Filtros");
  await page.waitForSelector(".series-table");
  await loaded();
  const table = () =>
    page.locator(".series-table .series-row").evaluateAll((rows) => rows.map((r) => [...r.querySelectorAll("input")].map((i) => i.value)));
  const reopen = async () => {
    await page.waitForTimeout(500);
    await page.reload();
    await openApp("Filtros", ".series-table");
  };
  const fillRow = async (index, values) => {
    const inputs = page.locator(".series-table .series-row").nth(index).locator("input");
    for (const [i, value] of values.entries()) if (value !== "") await inputs.nth(i).fill(value);
  };
  const width = (await table())[0].length;
  assert(width === 6, `la tabla debía tener cinco medidas y un resultado por punto (vi ${width} columnas)`);
  const points = [
    ["500", "1.2", "5", "5", "1.2", "10"],
    ["1500", "", "5", "", "2.9", "20"],
    ["4000", "0.8", "5", "5", "0.7", "30"],
  ];
  for (const [i, row] of points.entries()) await fillRow(i, row);
  await reopen();
  assert(JSON.stringify(await table()) === JSON.stringify(points), `la tabla debía volver igual, vi ${JSON.stringify(await table())}`);

  step("estudiante: un borrador anterior, solo con filas completas, sigue cargando");
  const draftKeys = () => page.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith("quantify-draft:")));
  const filtrosKey = (await draftKeys()).find((k) => k.endsWith(":filtros"));
  await page.evaluate((key) => {
    const draft = JSON.parse(localStorage.getItem(key));
    for (const m of draft.measurements) if (m.values?.length === 3) m.values.splice(1, 1);
    draft.finalResults = draft.finalResults.filter((r) => !r.symbol.endsWith("#1")).map((r) => ({ ...r, symbol: r.symbol.replace("#2", "#1") }));
    localStorage.setItem(key, JSON.stringify(draft));
  }, filtrosKey);
  await page.reload();
  await openApp("Filtros", ".series-table");
  const old = [points[0], points[2], Array(width).fill("")];
  assert(JSON.stringify(await table()) === JSON.stringify(old), `el borrador anterior debía cargar igual, vi ${JSON.stringify(await table())}`);

  step("estudiante: el punto quitado de la tabla no vuelve");
  await page.waitForLoadState("networkidle");
  const fewPoints = '.series-preview:has-text("Cargá al menos 2 puntos completos")';
  assert((await page.locator(fewPoints).count()) === 0, "con dos puntos completos la vista previa no debía pedir más");
  await page.locator(".remove-series-row").first().click();
  await page.waitForSelector(fewPoints, { timeout: 5_000 });
  await reopen();
  const removed = [points[2], ...Array.from({ length: 2 }, () => Array(width).fill(""))];
  assert(JSON.stringify(await table()) === JSON.stringify(removed), `el punto quitado no debía volver, vi ${JSON.stringify(await table())}`);

  step("estudiante: entregar una práctica mientras escribe en otra no borra el borrador de la otra");
  pointResult = false;
  await reopen();
  await page.selectOption("#subgroup-select", "1");
  const ids = await page.evaluate(async () => {
    const def = await (await fetch("/api/practices/filtros/definition")).json();
    return Object.fromEntries(def.quantities.map((q) => [q.symbol, q.id]));
  });
  for (const [symbol, value] of Object.entries({ R: "220", C1: "1e-8", C2: "4.7e-8", fpasaje_exp: "2200", fbloqueo_exp: "950" })) {
    await page.locator(`.measurement-row[data-quantity-id="${ids[symbol]}"] .measure-value`).first().fill(value);
  }
  const l = page.locator(`.measurement-row--given[data-quantity-id="${ids.L}"]`);
  await l.locator(".measure-given-value").fill("0.047");
  await l.locator(".measure-given-u").fill("0.001");
  await fillRow(1, points[0].slice(0, 5));
  await fillRow(2, ["1500", "", "5", "", "2.9"]);
  const gate = Promise.withResolvers();
  let sent = null;
  await page.route("**/practice-subgroup", async (route) => {
    await gate.promise;
    await route.continue();
  });
  await page.route("**/api/submissions/form", async (route) => {
    sent = route.request().postDataJSON();
    await route.continue();
  });
  await page.click("#submit-button");
  await page.waitForSelector('#submit-status:has-text("Entregando")');
  await nav("Tratamiento estad");
  await page.waitForSelector(L_VALUE);
  await loaded();
  await page.selectOption("#subgroup-select", "2");
  await page.fill(COMMENT, "siete");
  const otherLock = (disabled) =>
    page.evaluate((d) => import("/lib.js").then((m) => m.setOtherDisabled(document.querySelector("#submit-button"), d)), disabled);
  assert(await page.isEnabled("#submit-button"), "la otra práctica debía poder entregarse");
  await otherLock(true);
  gate.resolve();
  await page.waitForSelector('.toast:has-text("Entrega guardada")');
  await page.waitForLoadState("networkidle");
  await page.waitForTimeout(500);
  assert((await page.inputValue("#subgroup-select")) === "2", "el subgrupo elegido en la otra práctica debía seguir");
  const onScreen = () => page.evaluate(() => [document.querySelector("#submit-status").textContent, document.querySelector("#latest-result").classList.contains("hidden")].join());
  assert((await onScreen()) === ",true", `la otra práctica no debía mostrar la entrega de Filtros, vi ${await onScreen()}`);
  assert(await page.isDisabled("#submit-button"), "el bloqueo propio de la otra práctica debía seguir");
  await otherLock(false);
  assert(sent.practice_id === "filtros" && !sent.student_comment, `debía entregarse Filtros con sus datos, vi ${sent.practice_id} "${sent.student_comment}"`);
  const pointIds = ["f", "VRpp", "Vgpp", "a", "b"].map((s) => ids[s]);
  const counts = sent.measurements.filter((m) => pointIds.includes(m.quantity_id)).map((m) => m.values.length);
  assert(counts.join() === "2,2,2,2,2", `la fila incompleta no debía entregarse, vi ${counts}`);
  assert(!(await draftKeys()).includes(filtrosKey), "el borrador entregado debía borrarse");
  await page.reload();
  await openApp("Tratamiento estad", L_VALUE);
  await expect("444", "siete", "después de entregar la otra práctica");

  step("estudiante: lo restaurado al cancelar una entrega queda como borrador");
  page.on("dialog", (dialog) => dialog.accept());
  await page.click('.tab.student-only[data-view="submissions"]');
  await page.click('.submission-item:has-text("Filtros")');
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForSelector(".series-table");
  await loaded();
  const restored = await table();
  assert(restored[0][0] === "4000" && restored[1][0] === "500", `la cancelación debía restaurar los puntos, vi ${JSON.stringify(restored)}`);
  await reopen();
  assert(JSON.stringify(await table()) === JSON.stringify(restored), `los valores restaurados debían seguir, vi ${JSON.stringify(await table())}`);

  const cancelAgain = async () => {
    await page.evaluate((key) => localStorage.removeItem(key), filtrosKey);
    await page.unroute("**/api/submissions/form");
    await apiPost(page, "/api/submissions/form", sent);
    await page.reload();
    await page.waitForSelector("#app-shell:not(.hidden)");
    await loaded();
    await page.click('.tab.student-only[data-view="submissions"]');
    await page.click('.submission-item:has-text("Filtros")');
    await page.waitForSelector("#submission-detail-body .cancel-submission-btn");
  };
  const same = async (when) => assert(JSON.stringify(await table()) === JSON.stringify(restored), `${when}: debían verse los puntos restaurados, vi ${JSON.stringify(await table())}`);

  step("estudiante: si el formulario no carga al cancelar, los valores aparecen en la próxima carga");
  await cancelAgain();
  fail = true;
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForSelector('#measurement-fields:has-text("No se pudo cargar")');
  fail = false;
  await openApp("Filtros", ".series-table");
  await same("después del error");

  step("estudiante: si no hay almacenamiento local, los valores restaurados igual aparecen");
  await cancelAgain();
  await page.evaluate(() => {
    window.realSetItem = Storage.prototype.setItem;
    Storage.prototype.setItem = () => {
      throw new Error("sin espacio");
    };
  });
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForSelector(".series-table");
  await loaded();
  await same("sin almacenamiento");

  step("estudiante: cambiar de grupo o de práctica mientras se restaura no pierde ni mezcla los valores");
  await cancelAgain();
  hold();
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForFunction(() => document.querySelector("#practice-select").value === "filtros" && document.querySelector("#measurement-fields").inert);
  await page.selectOption("#group-select", second);
  await release();
  await loaded();
  assert((await table()).flat().every((v) => v === ""), `el otro grupo no debía recibir los puntos, vi ${JSON.stringify(await table())}`);
  hold();
  await page.selectOption("#group-select", first);
  await nav("Tratamiento estad");
  await release();
  await loaded();
  await expect("444", "siete", "al pasar a otra práctica mientras se restaura");
  await openApp("Filtros", ".series-table");
  assert((await page.inputValue("#group-select")) === first, "debía seguir en el grupo de la entrega");
  await same("después de cambiar de grupo y de práctica");

  step("estudiante: si la entrega falla cuando ya está en otra práctica, el error va solo en el aviso");
  await page.route("**/api/submissions/form", async (route) => {
    await failGate.promise;
    await route.fulfill({ status: 400, json: { error: "Falla de prueba" } });
  });
  const failGate = Promise.withResolvers();
  await page.selectOption("#subgroup-select", "1");
  await page.click("#submit-button");
  await page.waitForSelector('#submit-status:has-text("Entregando")');
  await nav("Tratamiento estad");
  await page.waitForSelector(L_VALUE);
  await loaded();
  failGate.resolve();
  await page.waitForSelector('.toast:has-text("Falla de prueba")');
  assert((await onScreen()) === ",true", `la otra práctica no debía mostrar el error, vi ${await onScreen()}`);

  step("estudiante: al entrar carga una sola vez y con el grupo por defecto");
  assert(secondGroup === second, "el segundo grupo debía ser el recién creado");
  await page.evaluate(() => fetch("/api/auth/me").then((r) => r.json())).then(({ user }) =>
    apiPost(page, "/api/auth/profile", {
      display_name: user.display_name,
      email: user.email,
      role: user.role,
      default_group_id: second,
      default_subgroup_number: 1,
    }),
  );
  const checks = [];
  page.on("request", (r) => existing.test(r.url()) && checks.push(new URL(r.url()).searchParams.get("group_id")));
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await loaded();
  await page.waitForLoadState("networkidle");
  assert(checks.join() === second, `debía consultar una vez el grupo ${second}, vi ${checks}`);
});
