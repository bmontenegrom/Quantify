import { ADMIN, STUDENT, TEACHER, addStudentToSecondGroup, apiPost, assert, step, withE2E } from "./lib.mjs";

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

  step("estudiante: el cronómetro en marcha sin marcas sigue al volver a abrir la práctica");
  const chrono = page.locator("#measurement-fields .chrono-widget").first();
  const marks = async () => parseInt(await chrono.locator(".chrono-count").textContent(), 10);
  const space = () =>
    page.evaluate(() => {
      document.activeElement?.blur();
      document.body.dispatchEvent(new KeyboardEvent("keydown", { code: "Space", key: " ", bubbles: true, cancelable: true }));
    });
  const seconds = async () => parseFloat(await chrono.locator(".chrono-display").textContent());
  const running = async () => (await chrono.locator(".chrono-mark").isEnabled()) && (await chrono.locator(".chrono-stop").isEnabled());
  const chronoShows = async (isRunning, count, when) => {
    const seen = [await running(), await marks()];
    assert(seen[0] === isRunning && seen[1] === count, `${when}: el cronómetro debía estar ${isRunning ? "en marcha" : "detenido"} con ${count} marcas, vi ${seen}`);
  };
  const reopenTratamiento = async () => {
    hold();
    await nav("Tratamiento estad");
    await page.waitForFunction(() => !document.querySelector("#measurement-fields").dataset.practiceId);
    await release();
    await page.waitForSelector(L_VALUE);
    await loaded();
  };
  await chrono.locator(".chrono-start").click();
  await page.waitForTimeout(300);
  const elapsed = await seconds();
  await reopenTratamiento();
  await chronoShows(true, 0, "sin marcas, al volver a abrir");
  assert((await seconds()) > elapsed && elapsed > 0, `el tiempo debía seguir desde ${elapsed}, vi ${await seconds()}`);

  step("estudiante: la barra espaciadora no marca el cronómetro mientras carga y las marcas previas siguen");
  await space();
  await space();
  assert((await marks()) === 2, `antes de recargar debía haber 2 marcas, vi ${await marks()}`);
  hold();
  await nav("Tratamiento estad");
  await page.waitForFunction(() => !document.querySelector("#measurement-fields").dataset.practiceId);
  await space();
  assert((await marks()) === 2, `mientras carga la barra no debía marcar, vi ${await marks()}`);
  await release();
  await chronoShows(true, 2, "al terminar de cargar");
  await chrono.locator(".chrono-mark").click();
  await space();
  await chronoShows(true, 4, "después de marcar con el botón y con la barra");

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
  await chronoShows(true, 4, "después de un error de carga");
  await chrono.locator(".chrono-stop").click();
  await chronoShows(false, 4, "al detenerlo");
  const stoppedAt = await seconds();
  await page.waitForTimeout(200);
  assert((await seconds()) === stoppedAt, "detenido, el tiempo no debía avanzar");

  step("estudiante: al pasar a otra práctica o a otro grupo y volver, el cronómetro aparece detenido con sus marcas");
  const startWithMark = async () => {
    await chrono.locator(".chrono-reset").click();
    await chrono.locator(".chrono-start").click();
    await chrono.locator(".chrono-mark").click();
    await chronoShows(true, 1, "al iniciarlo de nuevo");
  };
  await startWithMark();
  await nav("Relajacion Exponencial");
  await page.waitForSelector(".series-table", { state: "attached" });
  await loaded();
  await reopenTratamiento();
  await chronoShows(false, 1, "al volver de otra práctica");
  await startWithMark();
  await page.selectOption("#group-select", second);
  await loaded();
  await chronoShows(false, 0, "en el otro grupo");
  await page.selectOption("#group-select", first);
  await loaded();
  await chronoShows(false, 1, "al volver al primer grupo");
  await startWithMark();
  fail = true;
  await nav("Relajacion Exponencial");
  await page.waitForSelector('#measurement-fields:has-text("No se pudo cargar")');
  fail = false;
  await reopenTratamiento();
  await chronoShows(false, 1, "al volver de otra práctica que no cargó");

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

  const openFiltros = async () => {
    await page.click('.tab.student-only[data-view="submissions"]');
    await page.click('.submission-item:has-text("Filtros")');
    await page.waitForSelector("#submission-detail-body .cancel-submission-btn");
  };

  step("estudiante: cambiar de grupo mientras se guarda una edición no traba el formulario");
  await openFiltros();
  await page.click("#submission-detail-body .edit-submission-btn");
  await page.waitForSelector(".series-table");
  await page.waitForFunction(() => document.querySelector("#measurement-fields").dataset.practiceId === "filtros");
  const saveEdit = async (group, fulfill) => {
    const answer = Promise.withResolvers();
    await page.route("**/api/submissions/*/edit", async (route) => {
      await answer.promise;
      await fulfill(route);
    });
    await page.click("#submit-button");
    await page.waitForSelector('#submit-status:has-text("Guardando cambios")');
    await page.selectOption("#group-select", group);
    answer.resolve();
  };
  await saveEdit(second, (route) => route.fulfill({ status: 400, json: { error: "Falla al editar" } }));
  await page.waitForSelector('#submit-status:has-text("Falla al editar")', { timeout: 5_000 });
  assert(await page.isEnabled("#submit-button"), "después del error debía poder guardarse de nuevo");
  await page.unroute("**/api/submissions/*/edit");
  await page.selectOption("#subgroup-select", "1");
  await saveEdit(first, (route) => route.continue());
  await page.waitForSelector("#submission-detail-body .cancel-submission-btn", { timeout: 10_000 });
  assert(await page.isEnabled("#submit-button"), "después de guardar no debía quedar trabado el botón");
  await page.unroute("**/api/submissions/*/edit");

  step("estudiante: lo restaurado al cancelar una entrega queda como borrador");
  const warnings = [];
  let accept = true;
  page.on("dialog", (dialog) => {
    warnings.push(dialog.message());
    return accept ? dialog.accept() : dialog.dismiss();
  });
  await openFiltros();
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForSelector(".series-table");
  await loaded();
  assert(warnings.length === 1 && !warnings[0].includes("borrador"), `sin borrador el aviso no debía mencionarlo: ${warnings}`);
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
    await openFiltros();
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

  step("estudiante: si ya hay un borrador, el aviso lo dice y al no aceptar quedan los dos");
  const filtrosDraft = () => page.evaluate((key) => localStorage.getItem(key), filtrosKey);
  const cancelClick = async (when) => {
    const count = warnings.length;
    await page.click("#submission-detail-body .cancel-submission-btn");
    for (let i = 0; warnings.length === count && i < 50; i++) await page.waitForTimeout(100);
    assert(warnings.at(-1).includes("Ya tenés un borrador guardado de esta práctica"), `${when}: el aviso debía mencionar el borrador, vi ${warnings.at(-1)}`);
  };
  await cancelAgain();
  accept = false;
  const mine = JSON.stringify({ measurements: [], finalResults: [], comment: "mi borrador" });
  await page.evaluate(([key, raw]) => localStorage.setItem(key, raw), [filtrosKey, mine]);
  await cancelClick("con borrador guardado");
  assert((await filtrosDraft()) === mine, "al no aceptar, el borrador debía quedar igual");
  await page.waitForTimeout(500);
  const kept = await page.evaluate(() => fetch("/api/submissions").then((r) => r.json()));
  assert(kept.some((s) => s.practice_id === "filtros"), "al no aceptar, la entrega debía seguir");
  await page.evaluate(async ([key, raw]) => {
    localStorage.removeItem(key);
    const { storeDraft } = await import("/forms-draft.js");
    const real = Storage.prototype.setItem;
    Storage.prototype.setItem = () => {
      throw new Error("sin espacio");
    };
    storeDraft(key, JSON.parse(raw));
    Storage.prototype.setItem = real;
  }, [filtrosKey, mine]);
  await cancelClick("con borrador en memoria");
  await page.route(existing, (route) => route.fulfill({ json: { submission_id: null, late: null } }));
  await nav("Filtros");
  await page.waitForFunction(() => document.querySelector("#measurement-fields").dataset.practiceId === "filtros");
  await page.unroute(existing);
  await openFiltros();
  await page.evaluate(async (key) => {
    (await import("/forms-draft.js")).clearDraft(key);
    const files = window.fetch;
    window.fetch = async (...args) => {
      const response = await files(...args);
      if (String(args[0]).includes("/academic/context")) {
        const comment = document.querySelector("#student-comment");
        comment.value = "recién escrito";
        comment.dispatchEvent(new Event("input", { bubbles: true }));
        window.fetch = files;
      }
      return response;
    };
  }, filtrosKey);
  await cancelClick("con texto sin guardar");
  assert((await filtrosDraft())?.includes("recién escrito"), "lo recién escrito debía quedar guardado");
  accept = true;
  await cancelClick("al aceptar");
  await page.waitForSelector(".series-table");
  await loaded();
  await same("al reemplazar el borrador");

  step("estudiante: al cancelar se marca la práctica en el menú y se avisa una vez si la lista no se actualiza");
  await cancelAgain();
  assert((await page.inputValue("#practice-select")) !== "filtros", "antes de cancelar debía estar elegida otra práctica");
  const listUrl = /\/api\/submissions$/;
  await page.route(listUrl, (route) => route.fulfill({ status: 500, json: { error: "Falla al actualizar la lista" } }));
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForSelector(".series-table");
  await loaded();
  const marked = await page.locator("#practice-nav-children .nav-child.active").evaluateAll((items) => items.map((i) => i.dataset.practiceId).join());
  assert(marked === "filtros", `en el menú debía quedar marcada Filtros, vi "${marked}"`);
  const toasts = (text) => page.locator(`.toast:has-text("${text}")`);
  await toasts("Falla al actualizar la lista").first().waitFor({ timeout: 5_000 });
  assert((await toasts("Falla al actualizar la lista").count()) === 1, "la falla al actualizar la lista debía avisarse una vez");
  await page.unroute(listUrl);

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

  step("estudiante: un subgrupo cambiado en otro lado se ve, salvo que haya elegido otro");
  const elsewhere = async (number) => {
    await page.unroute("**/practice-subgroup");
    await apiPost(page, `/api/academic/groups/${first}/practice-subgroup`, { practice_id: "filtros", subgroup_number: number });
    await page.evaluate(() => import("/forms.js").then((m) => m.refreshOwnSubgroups()));
    return page.inputValue("#subgroup-select");
  };
  await openApp("Filtros", ".series-table");
  assert((await elsewhere(1)) === "1", "debía verse el subgrupo asignado");
  assert((await elsewhere(2)) === "2", "debía verse el subgrupo cambiado en otro lado");
  await page.selectOption("#subgroup-select", "3");
  assert((await elsewhere(1)) === "3", "el subgrupo elegido por el alumno debía seguir");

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

  step("estudiante: si ya no está en el grupo de la entrega, los valores van al grupo que le queda");
  await page.click('.tab.student-only[data-view="submissions"]');
  await page.unroute("**/api/submissions/form");
  await apiPost(page, "/api/submissions/form", sent);
  const { page: admin, context: adminContext } = await login(ADMIN, "admin");
  const studentId = await page.evaluate(() => fetch("/api/auth/me").then((r) => r.json()).then(({ user }) => user.id));
  await apiPost(admin, `/api/academic/groups/${first}/members/remove`, { user_id: studentId });
  await adminContext.close();
  await page.evaluate(() => Object.keys(localStorage).filter((k) => k.endsWith(":filtros")).forEach((k) => localStorage.removeItem(k)));
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await loaded();
  await openFiltros();
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForSelector(".series-table");
  await loaded();
  assert((await page.inputValue("#group-select")) === second, "el formulario debía abrirse en el grupo que le queda");
  await same("en el grupo que le queda");
  await reopen();
  assert((await page.inputValue("#group-select")) === second, "al recargar debía seguir en el grupo que le queda");
  await same("en el grupo que le queda, al recargar");

  step("estudiante: si la práctica ya no está disponible, no puede editar ni cancelar y la entrega sigue");
  await apiPost(page, `/api/academic/groups/${second}/practice-subgroup`, { practice_id: "filtros", subgroup_number: 1 });
  const { id: blocked } = await apiPost(page, "/api/submissions/form", { ...sent, group_id: second, subgroup_number: 1 });
  await page.evaluate(() => Object.keys(localStorage).filter((k) => k.endsWith(":filtros")).forEach((k) => localStorage.removeItem(k)));
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await loaded();
  await openFiltros();
  const { page: manager, context: managerContext } = await login(ADMIN, "admin");
  await apiPost(manager, `/api/academic/courses/${sent.course_id}/practices/remove`, { practice_id: "filtros" });
  const refusal = async (button, text) => {
    await page.evaluate(() => (document.querySelector("#submission-detail-body .edit-banner-status").textContent = ""));
    await page.click(`#submission-detail-body .${button}-submission-btn`);
    await page.waitForSelector(`.edit-banner-status:has-text("${text}")`, { timeout: 10_000 });
  };
  const noEdit = "No podés editar esta entrega porque ya no tenés disponible el curso o la práctica. Consultá con tu docente.";
  const noCancel = "No podés cancelar esta entrega porque ya no tenés disponible el curso o la práctica, y perderías de vista tus datos. Consultá con tu docente.";
  const deletes = [];
  page.on("request", (r) => r.method() === "DELETE" && deletes.push(r.url()));
  const unknown = "No se pudo comprobar si seguís teniendo el curso y la práctica. Probá de nuevo.";
  const contextFails = () => page.route("**/api/academic/context", (route) => route.fulfill({ status: 500, json: { error: "Sin contexto" } }));
  const asked = warnings.length;
  await contextFails();
  await refusal("cancel", noCancel);
  assert(warnings.length === asked + 1 && deletes.length === 1, "si no pudo actualizarse y antes estaba disponible, debía responder el servidor");
  await page.unroute("**/api/academic/context");
  const inProgress = () => page.evaluate(() => {
    const fields = document.querySelector("#measurement-fields");
    return [fields.dataset.practiceId, fields.dataset.groupId, document.querySelector("#student-comment").value, document.querySelector("#practice-nav-children .active")?.dataset.practiceId].join();
  });
  const navFiltros = page.locator('#practice-nav-children .nav-child:has-text("Filtros")');
  await page.evaluate(() => (document.querySelector("#student-comment").value = "en curso"));
  const before = await inProgress();
  assert((await navFiltros.count()) === 1, "antes de comprobar el acceso, Filtros debía seguir en el menú");
  await refusal("edit", noEdit);
  assert((await navFiltros.count()) === 0, "al rechazar la edición, Filtros debía salir del menú");
  assert((await inProgress()) === before, `el formulario en curso no debía cambiar: era ${before}, vi ${await inProgress()}`);
  await refusal("cancel", noCancel);
  assert(warnings.length === asked + 1 && deletes.length === 1, "sin acceso no debía pedir confirmación ni borrar");
  await contextFails();
  await refusal("edit", unknown);
  await refusal("cancel", unknown);
  assert(warnings.length === asked + 1 && deletes.length === 1, "si no pudo comprobarse el acceso no debía pedir confirmación ni borrar");
  await page.unroute("**/api/academic/context");
  await page.click('.tab.student-only[data-view="submissions"]');
  await page.waitForSelector(`.submission-item[data-id="${blocked}"]`, { timeout: 10_000 });
  const remaining = await page.evaluate(() => fetch("/api/submissions").then((r) => r.json()));
  assert(remaining.some((s) => s.id === blocked), "la entrega debía seguir en el servidor");
  await page.waitForTimeout(500);
  assert(!(await draftKeys()).some((k) => k.endsWith(":filtros")), `no debía guardarse un borrador, vi ${await draftKeys()}`);

  step("estudiante: si la práctica se vuelve a habilitar, puede abrirla y editar sin recargar la página");
  await apiPost(manager, `/api/academic/groups/${first}/members`, { user_id: studentId });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await loaded();
  await openFiltros();
  await apiPost(manager, `/api/academic/courses/${sent.course_id}/practices`, { practice_id: "filtros" });
  accept = false;
  await page.click("#submission-detail-body .cancel-submission-btn");
  await navFiltros.click({ timeout: 10_000 });
  await page.waitForFunction(() => document.querySelector("#practica-title").textContent.includes("Filtros"), null, { timeout: 10_000 });
  assert((await page.inputValue("#group-select")) === second, "al abrir la práctica habilitada debía seguir en su grupo");
  accept = true;
  await openFiltros();
  await page.evaluate(() => delete Element.prototype.checkVisibility);
  const holdContext = async () => {
    const gate = Promise.withResolvers();
    await page.route("**/api/academic/context", async (route) => {
      await gate.promise;
      await route.continue();
    });
    return async () => {
      const answered = page.waitForResponse("**/api/academic/context");
      gate.resolve();
      await answered;
      await page.unroute("**/api/academic/context");
    };
  };
  const locked = () => page.locator("#submission-detail-body .edit-banner-actions button").evaluateAll((buttons) => buttons.map((b) => b.disabled).join());
  for (const button of ["edit", "cancel"]) {
    accept = false;
    const releaseContext = await holdContext();
    await page.click(`#submission-detail-body .${button}-submission-btn`);
    assert((await locked()) === "true,true", `con ${button} en curso los dos botones debían quedar bloqueados, vi ${await locked()}`);
    if (button === "edit") {
      await nav("Tratamiento estad");
      await page.waitForSelector(L_VALUE);
      await loaded();
    }
    await releaseContext();
    await page.waitForFunction(() => [...document.querySelectorAll("#submission-detail-body .edit-banner-actions button")].every((b) => !b.disabled), null, { timeout: 10_000 });
    if (button === "edit") {
      const title = await page.textContent("#practica-title");
      assert(title.includes("Tratamiento"), `si ya se fue a otra práctica no debía abrirse la edición, vi ${title}`);
      await openFiltros();
    }
  }
  accept = true;
  const editing = async (when) => {
    await page.waitForFunction(() => document.querySelector("#measurement-fields").dataset.practiceId === "filtros" && document.querySelector("#practica-title").textContent.startsWith("Editar"), null, { timeout: 10_000 });
    await same(when);
  };
  await page.click("#submission-detail-body .edit-submission-btn");
  await editing("al editar con la práctica habilitada de nuevo");

  const course = await manager.evaluate((id) => fetch("/api/academic/context").then((r) => r.json()).then((c) => c.courses.find((x) => x.id === id)), sent.course_id);
  const setActive = (active) => apiPost(manager, `/api/academic/courses/${course.id}`, { ...course, active });
  const courseRestored = async () => {
    await setActive(false);
    await page.reload();
    await page.waitForSelector("#app-shell:not(.hidden)");
    await page.waitForSelector('#course-select option:has-text("Sin cursos asignados")', { state: "attached" });
    await setActive(true);
    await openFiltros();
    assert((await page.locator(`#course-select option[value="${course.id}"]`).count()) === 0, "el curso reactivado todavía no debía estar en el selector");
  };

  step("estudiante: si reactivan el curso, puede editar sin recargar la página");
  await courseRestored();
  await page.click("#submission-detail-body .edit-submission-btn");
  await editing("al editar con el curso reactivado");
  assert((await page.inputValue("#course-select")) === sent.course_id, "debía quedar elegido el curso de la entrega");
  assert((await page.inputValue("#group-select")) === second, "sin un grupo anterior debía quedar elegido el grupo por defecto");

  step("estudiante: si reactivan el curso, al cancelar los valores quedan en el formulario");
  await courseRestored();
  await managerContext.close();
  await page.evaluate((id) => import("/state.js").then(({ state }) => Object.assign(state, { editingSubmissionId: id, editingPracticeId: "filtros" })), blocked);
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForFunction(() => document.querySelector("#measurement-fields").dataset.practiceId === "filtros", null, { timeout: 10_000 });
  assert((await page.inputValue("#group-select")) === second, "debía quedar elegido el grupo de la entrega");
  await same("al cancelar con el curso reactivado");
  assert(!(await page.textContent("#practica-title")).startsWith("Editar"), "después de cancelar no debía quedar editando la entrega borrada");

  step("estudiante: puede editar desde el resultado que aparece al entregar");
  assert((await page.inputValue("#subgroup-select")) === "1", "debía seguir el subgrupo de la entrega");
  await page.click("#submit-button");
  await page.click("#latest-result .edit-submission-btn", { timeout: 10_000 });
  await editing("al editar desde el resultado");

  step("docente: publica una práctica con valores por defecto");
  const { page: teacher, context: teacherContext } = await login(TEACHER, "docente");
  await apiPost(teacher, "/api/practices", { name: "Defecto", analysis_kind: "estadistico" });
  const quantity = (body) => apiPost(teacher, "/api/practices/defecto/quantities", { unit: "m", repeated: false, input_widget: "teclado", ...body });
  await quantity({ symbol: "a", name: "Aguja", default_value: 7, optional: true });
  await quantity({ symbol: "b", name: "Barra", default_value: 5, repeated: true });
  await quantity({ symbol: "c", name: "Cuerda", default_value: 3, default_u: 0.1, is_given: true, has_uncertainty: true });
  await apiPost(teacher, "/api/practices/defecto/results", { symbol: "y", name: "Salida", unit: "m", formula: "b + c", is_final: true });
  await apiPost(teacher, "/api/practices/defecto/status", { status: "publicada" });
  await apiPost(teacher, `/api/academic/courses/${sent.course_id}/practices`, { practice_id: "defecto" });
  await apiPost(teacher, "/api/practices", { name: "Oscilador", analysis_kind: "estadistico" });
  await apiPost(teacher, "/api/practices/oscilador/quantities", { symbol: "d", name: "Vaivén", unit: "s", quantity: "tiempo", repeated: true, input_widget: "cronometro" });
  await apiPost(teacher, "/api/practices/oscilador/results", { symbol: "y", name: "Salida", unit: "s", formula: "d", is_final: true });
  await apiPost(teacher, "/api/practices/oscilador/status", { status: "publicada" });
  await apiPost(teacher, `/api/academic/courses/${sent.course_id}/practices`, { practice_id: "oscilador" });
  await apiPost(teacher, "/api/practices", { name: "Tardía", analysis_kind: "estadistico" });
  await apiPost(teacher, "/api/practices/tardia/determinations", { determinations: { count: 2, label: "Medida", average: true, display: "bloques" } });
  const late = {
    p: { symbol: "p", name: "Pesa" },
    r: { symbol: "r", name: "Soga", per_determination: true },
    g: { symbol: "g", name: "Gravedad", is_given: true, has_uncertainty: true },
    t: { symbol: "t", name: "Tirante" },
  };
  for (const [symbol, body] of Object.entries(late)) {
    late[symbol] = { unit: "m", repeated: false, input_widget: "teclado", ...body };
    late[symbol].id = (await apiPost(teacher, "/api/practices/tardia/quantities", late[symbol])).id;
  }
  await apiPost(teacher, "/api/practices/tardia/results", { symbol: "y", name: "Salida", unit: "m", formula: "p + r + g + t", is_final: true });
  await apiPost(teacher, "/api/practices/tardia/status", { status: "publicada" });
  await apiPost(teacher, `/api/academic/courses/${sent.course_id}/practices`, { practice_id: "tardia" });

  const field = (name, input = ".measure-value") => page.locator(`.measurement-row:has-text("${name}") ${input}`);
  const defaults = async () => {
    const all = [field("Aguja"), field("Barra"), field("Cuerda", ".measure-given-value"), field("Cuerda", ".measure-given-u")];
    return (await Promise.all(all.map((f) => f.evaluateAll((inputs) => inputs.map((i) => i.value).join("/"))))).join();
  };
  const shows = async (expected, when) => assert((await defaults()) === expected, `${when}: debía ver "${expected}", vi "${await defaults()}"`);
  const openDefecto = () => openApp("Defecto", '.measurement-row:has-text("Aguja")');
  const reloadDefecto = async () => {
    await page.waitForTimeout(500);
    await page.reload();
    await openDefecto();
  };

  step("estudiante: sin borrador aparecen los valores por defecto");
  await page.reload();
  await openDefecto();
  await shows("7,5,3,", "sin borrador");

  step("estudiante: una magnitud que no está en el borrador muestra su valor por defecto");
  await field("Barra").fill("6");
  await page.waitForTimeout(500);
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await loaded();
  await page.evaluate(async () => {
    const { quantities } = await (await fetch("/api/practices/defecto/definition")).json();
    const added = quantities.find((q) => q.symbol === "a").id;
    const key = Object.keys(localStorage).find((k) => k.endsWith(":defecto"));
    const draft = JSON.parse(localStorage.getItem(key));
    draft.measurements = draft.measurements.filter((m) => m.quantity_id !== added);
    localStorage.setItem(key, JSON.stringify(draft));
  });
  await openDefecto();
  await shows("7,6,3,", "con un borrador anterior a la magnitud");

  step("estudiante: los valores por defecto que borró siguen vacíos");
  await field("Aguja").fill("");
  await field("Barra").fill("");
  await field("Cuerda", ".measure-given-value").fill("");
  hold();
  await nav("Defecto");
  await page.waitForFunction(() => !document.querySelector("#measurement-fields").dataset.practiceId);
  await release();
  await loaded();
  await shows(",,,", "al volver a abrir la práctica");
  await reloadDefecto();
  await shows(",,,", "al recargar la página");

  step("estudiante: ve el valor por defecto que el docente agrega después a una magnitud que ya estaba en el borrador");
  const openTardia = () => openApp("Tardía", '.measurement-row:has-text("Pesa")');
  const reloadTardia = async () => {
    await page.waitForTimeout(500);
    await page.reload();
    await openTardia();
  };
  const lateShows = async (expected, when) => {
    const all = [field("Pesa"), field("Soga"), field("Gravedad", ".measure-given-value"), field("Tirante")];
    const seen = (await Promise.all(all.map((f) => f.evaluateAll((inputs) => inputs.map((i) => i.value).join("/"))))).join();
    assert(seen === expected, `${when}: debía ver "${expected}", vi "${seen}"`);
  };
  await openTardia();
  await field("Tirante").fill("1.5");
  await page.fill(COMMENT, "solo el comentario");
  await reloadTardia();
  await lateShows(",/,,1.5", "sin valores por defecto");
  for (const [symbol, value] of [["p", 5], ["r", 6], ["g", 9.8], ["t", 8]]) {
    const { id, ...body } = late[symbol];
    await apiPost(teacher, `/api/practices/tardia/quantities/${id}`, { ...body, default_value: value });
  }
  await apiPost(teacher, "/api/practices/tardia/versions", {});
  await reloadTardia();
  await lateShows("5,6/6,9.8,1.5", "con los valores por defecto nuevos");
  await field("Pesa").fill("");
  await field("Soga").nth(1).fill("");
  await field("Gravedad", ".measure-given-value").fill("");
  await reloadTardia();
  await lateShows(",6/,,1.5", "después de borrar los valores por defecto nuevos");

  step("estudiante: el valor por defecto que el docente corrige reemplaza al que no tocó, con un aviso");
  await apiPost(teacher, "/api/practices", { name: "Corregida", analysis_kind: "estadistico" });
  await apiPost(teacher, "/api/practices/corregida/determinations", { determinations: { count: 2, label: "Medida", average: true, display: "bloques" } });
  const fixable = {
    p: { name: "Pesa", default_value: 5 },
    s: { name: "Soga", default_value: 6, per_determination: true },
    g: { name: "Gravedad", unit: "m/s^2", default_value: 9.8, is_given: true, has_uncertainty: true },
    d: { name: "Densidad", unit: "kg/m3", default_value: 7300.1 },
    f: { name: "Fuerza", unit: "N", default_value: 2, is_given: true, fixed: true, has_uncertainty: false },
    t: { name: "Tirante", default_value: 8 },
    k: { name: "Kilate", default_value: 3 },
    n: { name: "Nuevo" },
    h: { name: "Hilo", default_value: 4, repeated: true },
  };
  const rowNames = Object.values(fixable).map((q) => q.name);
  for (const [symbol, body] of Object.entries(fixable)) {
    fixable[symbol] = { symbol, unit: "m", repeated: false, input_widget: "teclado", optional: true, ...body };
    fixable[symbol].id = (await apiPost(teacher, "/api/practices/corregida/quantities", fixable[symbol])).id;
  }
  await apiPost(teacher, "/api/practices/corregida/results", { symbol: "y", name: "Salida", unit: "m", formula: "p + s", is_final: true });
  await apiPost(teacher, "/api/practices/corregida/status", { status: "publicada" });
  await apiPost(teacher, `/api/academic/courses/${sent.course_id}/practices`, { practice_id: "corregida" });
  const correct = async (values) => {
    for (const [symbol, default_value] of Object.entries(values)) {
      const { id, ...body } = fixable[symbol];
      await apiPost(teacher, `/api/practices/corregida/quantities/${id}`, { ...body, default_value });
    }
    await apiPost(teacher, "/api/practices/corregida/versions", {});
  };
  const correctedRows = (target) =>
    target.evaluate((names) => {
      const rows = [...document.querySelectorAll("#measurement-fields .measurement-row:not([data-final-result])")];
      return names.map((name) =>
        rows
          .filter((row) => row.querySelector("legend").textContent.includes(name))
          .map((row) => {
            const inputs = [...row.querySelectorAll(".measure-value, .measure-given-value")].map((i) => i.value);
            return [inputs.join("+") || (row.querySelector(".fixed-given")?.textContent ?? ""), ...[...row.querySelectorAll(".warnings")].map((p) => p.textContent)].join(" | ");
          })
          .join(" / "),
      );
    }, rowNames);
  const correctedShows = async (expected, when, target = page) => {
    const seen = await correctedRows(target);
    assert(JSON.stringify(seen) === JSON.stringify(expected), `${when}: debía ver ${JSON.stringify(expected)}, vi ${JSON.stringify(seen)}`);
  };
  const openCorregida = () => openApp("Corregida", '.measurement-row:has-text("Pesa")');
  const reloadCorregida = async () => {
    await page.waitForTimeout(500);
    await page.reload();
    await openCorregida();
  };
  const changed = (before) => `Tu docente cambió este valor: antes era ${before}.`;
  const densityUnit = page.locator('.measurement-row:has-text("Densidad") .unit-select');
  await page.reload();
  await openCorregida();
  await correctedShows(["5", "6 / 6", "9.8", "7300.1", "2 N", "8", "3", "", "4"], "antes de corregir");
  await densityUnit.selectOption({ label: "g/cm³" });
  await field("Densidad").fill("7.3001");
  await field("Gravedad", ".measure-given-u").fill("0.02");
  await field("Tirante").fill("1.5");
  await page.waitForTimeout(500);
  await correct({ p: 5.5, s: 6.5, g: 9.79, d: 7200, f: 2.5, t: 8.5, n: 1, h: null });
  await reloadCorregida();
  await correctedShows(
    [
      `5.5 | ${changed("5 m")}`,
      `6.5 | ${changed("6 m")} / 6.5 | ${changed("6 m")}`,
      `9.79 | ${changed("9,8 m/s²")}`,
      `7.2 | ${changed("7300,1 kg/m³")}`,
      `2,5 N | ${changed("2 N")}`,
      "1.5",
      "3",
      "1",
      " | Tu docente quitó este valor: antes era 4 m.",
    ],
    "con los valores corregidos",
  );
  assert((await field("Gravedad", ".measure-given-u").inputValue()) === "0.02", "la incertidumbre escrita debía seguir");
  assert((await densityUnit.evaluate((s) => s.selectedOptions[0].textContent)) === "g/cm³", "la unidad elegida debía seguir");

  step("estudiante: el aviso se va al editar el campo y no aparece en lo que cambió");
  await field("Pesa").fill("5.6");
  assert((await correctedRows(page))[0] === `5.6 | ${changed("5 m")}`, `mientras escribe, el aviso debía seguir, vi ${(await correctedRows(page))[0]}`);
  await field("Soga").nth(1).fill("7");
  await field("Gravedad", ".measure-given-value").fill("9.81");
  await field("Hilo").fill("4.2");
  await field("Hilo").blur();
  const edited = await correctedRows(page);
  assert(
    JSON.stringify([0, 1, 2, 8].map((i) => edited[i])) === JSON.stringify(["5.6", `6.5 | ${changed("6 m")} / 7`, "9.81", "4.2"]),
    `al editar un campo debía irse solo su aviso, vi ${JSON.stringify(edited)}`,
  );
  await page.waitForTimeout(500);
  await correct({ p: 5.7, s: 6.6, g: 9.8, h: 4.3 });
  await reloadCorregida();
  await correctedShows(["5.6", `6.6 | ${changed("6,5 m")} / 7`, "9.81", "7.2", "2,5 N", "1.5", "3", "1", "4.2"], "con campos cambiados");

  step("estudiante: varias réplicas se conservan aunque una sea el valor por defecto anterior");
  await field("Hilo").fill("4.3");
  await page.click('.measurement-row:has-text("Hilo") .add-replica');
  await field("Hilo").nth(1).fill("4.4");
  await page.waitForTimeout(500);
  await correct({ h: 4.5 });
  await reloadCorregida();
  assert((await correctedRows(page))[8] === "4.3+4.4", `las réplicas debían seguir, vi ${(await correctedRows(page))[8]}`);

  step("estudiante: entrega el valor corregido y al editar o cancelar sigue viendo lo que entregó");
  await page.evaluate(() => Object.keys(localStorage).filter((k) => k.endsWith(":corregida")).forEach((k) => localStorage.removeItem(k)));
  await page.reload();
  await openCorregida();
  await page.fill(COMMENT, "sin tocar los valores");
  await page.waitForTimeout(500);
  await correct({ p: 5.8, s: 6.7, g: 9.82 });
  await reloadCorregida();
  await page.waitForLoadState("networkidle");
  const correctedPost = page.waitForRequest("**/api/submissions/form");
  await page.click("#submit-button");
  const correctedSent = (await correctedPost).postDataJSON().measurements;
  const sentFor = (symbol) => correctedSent.find((m) => m.quantity_id === fixable[symbol].id);
  const sentValues = JSON.stringify([sentFor("p").values, sentFor("s").operator_replicas, sentFor("g").values]);
  assert(sentValues === "[[5.8],[[6.7],[6.7]],[9.82]]", `debían entregarse los valores corregidos, vi ${sentValues}`);
  await page.waitForSelector("#latest-result .cancel-submission-btn", { timeout: 10_000 });
  await correct({ p: 5.9, s: 6.8, g: 9.83, h: null });
  const own = ["5.8", "6.7 / 6.7", "9.82", "7200", "2,5 N", "8.5", "3", "1", "4.5"];
  const openCorregidaDetail = async () => {
    await page.click('.tab.student-only[data-view="submissions"]');
    await page.click('.submission-item:has-text("Corregida")');
    await page.waitForSelector("#submission-detail-body .cancel-submission-btn");
  };
  const corregidaLoaded = (isEditing) =>
    page.waitForFunction(
      (e) => document.querySelector("#measurement-fields").dataset.practiceId === "corregida" && document.querySelector("#practica-title").textContent.startsWith("Editar") === e,
      isEditing,
      { timeout: 10_000 },
    );
  await openCorregidaDetail();
  await page.click("#submission-detail-body .edit-submission-btn");
  await corregidaLoaded(true);
  await correctedShows(own, "al editar la entrega");
  await openCorregidaDetail();
  await page.click("#submission-detail-body .cancel-submission-btn");
  await corregidaLoaded(false);
  await correctedShows(own, "al cancelar la entrega");

  step("docente: al probar el borrador ve el valor nuevo sin el aviso para el alumno");
  const previewLoaded = () => teacher.waitForSelector("#draft-preview-fill:not([disabled])");
  await teacher.evaluate(() => import("/forms.js").then((m) => m.openDraftPreview("corregida")));
  await previewLoaded();
  await teacher.locator('.measurement-row:has-text("Tirante") .measure-value').fill("1.5");
  await correct({ p: 6, s: 7, g: 9.84, k: null, t: 8.6 });
  await teacher.evaluate(() => import("/forms.js").then((m) => m.loadSubmissionForm()));
  await previewLoaded();
  await correctedShows(["6", "7 / 7", "9.84", "7200", "2,5 N", "1.5", "", "1", ""], "en la prueba del borrador", teacher);
  await teacherContext.close();
  await openDefecto();

  step("estudiante: lo que entregó vacío sigue vacío al editar y al cancelar");
  await field("Barra").fill("4");
  await page.click('.measurement-row:has-text("Barra") .add-replica');
  await field("Barra").nth(1).fill("4.5");
  await field("Cuerda", ".measure-given-value").fill("2");
  await field("Cuerda", ".measure-given-u").fill("0.2");
  await page.waitForLoadState("networkidle");
  await page.click("#submit-button");
  await page.waitForSelector("#latest-result .cancel-submission-btn", { timeout: 10_000 });
  const openDefectoDetail = async () => {
    await page.click('.tab.student-only[data-view="submissions"]');
    await page.click('.submission-item:has-text("Defecto")');
    await page.waitForSelector("#submission-detail-body .cancel-submission-btn");
  };
  const cancelUrl = /\/api\/submissions\/[^/]+\?attachments=/;
  const holdCancel = async (banner, answer) => {
    const gate = Promise.withResolvers();
    await page.route(cancelUrl, async (route) => {
      await gate.promise;
      await answer(route);
    });
    const requested = page.waitForRequest(cancelUrl);
    await page.click(`${banner} .cancel-submission-btn`);
    await requested;
    await openDefectoDetail();
    assert((await locked()) === "true,true", `con la cancelación en curso, al reabrir la entrega los botones debían seguir bloqueados, vi ${await locked()}`);
    return gate.resolve;
  };
  const failCancel = await holdCancel("#latest-result", (route) => route.fulfill({ status: 500, json: { error: "Falla al cancelar" } }));
  await openFiltros();
  assert((await locked()) === "false,false", `la cancelación de una entrega no debía bloquear otra, vi ${await locked()}`);
  await openDefectoDetail();
  failCancel();
  await page.waitForSelector("#submission-detail-body .cancel-submission-btn:enabled", { timeout: 10_000 });
  assert((await toasts("Falla al cancelar").count()) === 1, "la falla al cancelar debía avisarse una vez");
  assert((await locked()) === "false,false", `si la cancelación falla los botones debían habilitarse, vi ${await locked()}`);
  await page.unroute(cancelUrl);
  await page.click("#submission-detail-body .edit-submission-btn");
  await page.waitForFunction(() => document.querySelector("#measurement-fields").dataset.practiceId === "defecto" && document.querySelector("#practica-title").textContent.startsWith("Editar"), null, { timeout: 10_000 });
  await shows(",4/4.5,2,0.2", "al editar la entrega");
  await openDefectoDetail();
  const finishCancel = await holdCancel("#submission-detail-body", (route) => route.continue());
  finishCancel();
  await page.waitForFunction(() => document.querySelector("#measurement-fields").dataset.practiceId === "defecto" && !document.querySelector("#practica-title").textContent.startsWith("Editar"), null, { timeout: 10_000 });
  await shows(",4/4.5,2,0.2", "al cancelar la entrega");
  await reloadDefecto();
  await shows(",4/4.5,2,0.2", "al recargar después de cancelar");

  const submitState = async () => [await page.textContent("#submit-status"), (await page.isEnabled("#submit-button")) ? "habilitado" : "bloqueado"].join();
  const submitShows = async (expected, when) => assert((await submitState()) === expected, `${when}: debía ver "${expected}", vi "${await submitState()}"`);
  const holdPost = async (url) => {
    const gate = Promise.withResolvers();
    const posts = [];
    await page.route(url, async (route) => {
      posts.push(route.request().url());
      const answer = await gate.promise;
      await (answer ? route.fulfill(answer) : route.continue());
    });
    return { posts, finish: gate.resolve };
  };
  const formUrl = "**/api/submissions/form";
  const editUrl = "**/api/submissions/*/edit";
  const refused = (error) => ({ status: 400, json: { error } });
  const reopenDefecto = async () => {
    hold();
    await nav("Defecto");
    await page.waitForFunction(() => !document.querySelector("#measurement-fields").dataset.practiceId);
    await release();
    await loaded();
  };
  const openEdit = async (openDetail) => {
    await openDetail();
    const definition = page.waitForResponse(/\/api\/submissions\/[^/]+\/definition/);
    await page.click("#submission-detail-body .edit-submission-btn");
    await definition;
    await loaded();
  };

  step("estudiante: con una entrega en curso, cada formulario sigue el estado de su propio envío");
  const failing = await holdPost(formUrl);
  await page.click("#submit-button");
  await page.waitForSelector('#submit-status:has-text("Entregando")');
  await reopenDefecto();
  await submitShows("Entregando...,bloqueado", "al volver a abrir la práctica durante la entrega");
  await openApp("Tratamiento estad", L_VALUE);
  await submitShows(",habilitado", "en otra práctica");
  await openEdit(openFiltros);
  await submitShows(",habilitado", "al editar la entrega de otra práctica");
  const failingEdit = await holdPost(editUrl);
  await page.click("#submit-button");
  await page.waitForSelector('#submit-status:has-text("Guardando cambios")');
  await openDefecto();
  await submitShows("Entregando...,bloqueado", "al volver a la práctica que se está entregando");
  failingEdit.finish(refused("Falla al editar Filtros"));
  await page.waitForSelector('.toast:has-text("Falla al editar Filtros")');
  await submitShows("Entregando...,bloqueado", "cuando termina el otro envío");
  await page.unroute(editUrl);
  failing.finish(refused("Falla al entregar Defecto"));
  await page.waitForSelector("#submit-button:enabled", { timeout: 10_000 });
  await submitShows("Falla al entregar Defecto,habilitado", "cuando la entrega falla");
  await page.unroute(formUrl);

  step("estudiante: volver a abrir la práctica durante la entrega no permite entregar dos veces");
  await page.waitForLoadState("networkidle");
  const saving = await holdPost(formUrl);
  await page.click("#submit-button");
  await page.waitForSelector('#submit-status:has-text("Entregando")');
  await reopenDefecto();
  await page.evaluate(() => document.querySelector("#submission-form").dispatchEvent(new Event("submit", { cancelable: true })));
  await page.waitForTimeout(300);
  await submitShows("Entregando...,bloqueado", "después de intentar entregar otra vez");
  const list = await holdPost(/\/api\/submissions$/);
  saving.finish();
  await page.waitForSelector('#submit-status:has-text("Entrega guardada")', { timeout: 10_000 });
  await page.waitForSelector("#latest-result .cancel-submission-btn");
  await nav("Defecto");
  await page.waitForSelector("#measurement-fields .view-existing-btn");
  list.finish();
  await page.waitForSelector("#submit-button:enabled", { timeout: 10_000 });
  await submitShows(",habilitado", "al volver a abrir la práctica recién entregada");
  await page.unroute(/\/api\/submissions$/);
  assert(saving.posts.length === 1, `debía entregarse una sola vez, vi ${saving.posts.length}`);
  await page.unroute(formUrl);

  step("estudiante: volver a abrir la edición mientras se guarda no permite guardar dos veces");
  await openEdit(openDefectoDetail);
  for (const answer of [refused("Falla al guardar Defecto"), null]) {
    const savingEdit = await holdPost(editUrl);
    await page.click("#submit-button");
    await page.waitForSelector('#submit-status:has-text("Guardando cambios")');
    await openEdit(openDefectoDetail);
    await submitShows("Guardando cambios...,bloqueado", "al volver a abrir la edición");
    savingEdit.finish(answer);
    if (answer) {
      await page.waitForSelector("#submit-button:enabled", { timeout: 10_000 });
      await submitShows("Falla al guardar Defecto,habilitado", "cuando el guardado falla");
    } else {
      await page.waitForSelector("#submission-detail-body .cancel-submission-btn", { timeout: 10_000 });
      assert(await page.isEnabled("#submit-button"), "después de guardar no debía quedar trabado el botón");
    }
    assert(savingEdit.posts.length === 1, `debía guardarse una sola vez, vi ${savingEdit.posts.length}`);
    await page.unroute(editUrl);
  }

  step("estudiante: al cancelar una entrega se ven sus lecturas y ningún cronómetro queda en marcha");
  const openOscilador = () => openApp("Oscilador", '.measurement-row:has-text("Vaivén")');
  const cancelOscilador = async (when) => {
    await page.click('.tab.student-only[data-view="submissions"]');
    await page.click('.submission-item:has-text("Oscilador")');
    await page.waitForSelector("#submission-detail-body .cancel-submission-btn");
    await page.evaluate(() => delete document.querySelector("#measurement-fields").dataset.practiceId);
    await page.click("#submission-detail-body .cancel-submission-btn");
    await page.waitForSelector("#measurement-fields .measure-value", { timeout: 10_000 });
    await loaded();
    const readings = await field("Vaivén").evaluateAll((inputs) => inputs.map((i) => Number(i.value)));
    assert(JSON.stringify(readings) === JSON.stringify(timed.measurements[0].values), `${when}: debían verse las lecturas entregadas, vi ${readings}`);
    const live = await page.evaluate(() => import("/state.js").then(({ state }) => [...state.chronometers.values()].filter((c) => c.state === "running").length));
    assert(live === 0, `${when}: no debía quedar ningún cronómetro en marcha, vi ${live}`);
  };
  await openOscilador();
  await chrono.locator(".chrono-start").click();
  for (let i = 0; i < 6; i++) {
    await page.waitForTimeout(60 + 10 * i);
    await chrono.locator(".chrono-mark").click();
  }
  const posted = page.waitForRequest(formUrl);
  await page.click("#submit-button");
  const timed = (await posted).postDataJSON();
  await page.waitForSelector("#latest-result .cancel-submission-btn", { timeout: 10_000 });
  await chronoShows(true, 6, "al entregar sin detenerlo");
  await cancelOscilador("con el cronómetro en marcha al entregar");

  await page.evaluate(() => Object.keys(localStorage).filter((k) => k.endsWith(":oscilador")).forEach((k) => localStorage.removeItem(k)));
  await page.reload();
  await openOscilador();
  await chrono.locator(".chrono-start").click();
  await chrono.locator(".chrono-mark").click();
  await apiPost(page, "/api/submissions/form", timed);
  await cancelOscilador("con el cronómetro iniciado después de entregar");

  const { page: assigner, context: assignerContext } = await login(ADMIN, "admin");
  const setUsual = (subgroup_number) =>
    apiPost(assigner, `/api/academic/groups/${second}/subgroups`, { assignments: [{ user_id: studentId, subgroup_number }] });
  const subgroupShows = async (expected, when) => {
    const seen = `${await page.inputValue("#subgroup-select")},${(await page.isEnabled("#subgroup-select")) ? "habilitado" : "bloqueado"}`;
    assert(seen === expected, `${when}: el subgrupo debía ser "${expected}", vi "${seen}"`);
  };
  const submitOscilador = async (subgroup, when) => {
    await page.waitForLoadState("networkidle");
    const answered = page.waitForResponse(formUrl);
    await page.click("#submit-button");
    const response = await answered;
    const saved = await response.json();
    assert(response.ok() && saved.subgroup_number === subgroup, `${when}: debía guardarse en el subgrupo ${subgroup}, vi ${response.status()} ${saved.error ?? saved.subgroup_number}`);
    await page.waitForLoadState("networkidle");
  };

  step("estudiante: si el docente le cambió el subgrupo, al cancelar ve el nuevo y entrega ahí");
  assert(timed.group_id === second, "la entrega debía ser del segundo grupo");
  await submitOscilador(1, "antes del cambio de subgrupo");
  await setUsual(2);
  await cancelOscilador("con el subgrupo cambiado");
  await subgroupShows("2,bloqueado", "con el subgrupo cambiado");
  await submitOscilador(2, "con el subgrupo cambiado");

  step("estudiante: si el docente le quitó el subgrupo, al cancelar puede elegir uno y entregar");
  await setUsual(null);
  await cancelOscilador("sin subgrupo habitual");
  await subgroupShows("2,habilitado", "sin subgrupo habitual");
  await page.selectOption("#subgroup-select", "3");
  await submitOscilador(3, "sin subgrupo habitual");

  step("estudiante: al cancelar sigue el subgrupo que había elegido");
  await cancelOscilador("con el subgrupo elegido");
  await subgroupShows("3,habilitado", "con el subgrupo elegido");
  await submitOscilador(3, "con el subgrupo elegido");

  step("estudiante: si no se pueden actualizar los subgrupos después de cancelar, el formulario sirve igual");
  const ownSubgroupsUrl = /\/api\/(academic\/context|auth\/me)$/;
  let earlier = deletes.length;
  let failed = 0;
  await page.route(ownSubgroupsUrl, (route) => {
    if (deletes.length === earlier) return route.continue();
    failed++;
    return route.fulfill({ status: 500, json: { error: "Sin subgrupos" } });
  });
  await cancelOscilador("sin poder actualizar los subgrupos");
  assert(failed === 2, `después de cancelar debían pedirse los subgrupos una vez, vi ${failed} pedidos`);
  await subgroupShows("3,habilitado", "sin poder actualizar los subgrupos");
  await page.unroute(ownSubgroupsUrl);
  await submitOscilador(3, "sin poder actualizar los subgrupos");

  const cancelHeld = async (button) => {
    const gate = Promise.withResolvers();
    earlier = deletes.length;
    await page.route(ownSubgroupsUrl, async (route) => {
      if (deletes.length > earlier) await gate.promise;
      await route.continue();
    });
    const refreshing = page.waitForRequest((r) => ownSubgroupsUrl.test(r.url()) && deletes.length > earlier);
    await page.click(button);
    await refreshing;
    return gate.resolve;
  };
  const cleared = async (when) => {
    const seen = await page.evaluate(() => {
      const text = (selector) => document.querySelector(selector).textContent;
      return [document.querySelector("#latest-result").classList.contains("hidden") ? "oculta" : "visible", text("#submit-status"), text("#practica-title"), text("#submit-button")].join();
    });
    assert(seen === "oculta,,Oscilador,Entregar", `${when}: no debía quedar nada de la entrega cancelada, vi "${seen}"`);
  };

  step("estudiante: apenas cancela desaparece el resultado de la entrega borrada");
  await page.waitForSelector('#submit-status:has-text("Entrega guardada")');
  const showForm = await cancelHeld("#latest-result .cancel-submission-btn");
  await cleared("al cancelar desde el resultado");
  showForm();
  await loaded();
  await page.unroute(ownSubgroupsUrl);
  await submitOscilador(3, "después de cancelar desde el resultado");

  step("estudiante: lo que hace mientras se actualizan los subgrupos después de cancelar no se pisa");
  await page.click("#latest-result .edit-submission-btn");
  await page.waitForSelector('#practica-title:has-text("Editar")');
  await loaded();
  await page.click('.tab.student-only[data-view="submissions"]');
  await page.click('.submission-item:has-text("Oscilador")');
  const releaseSubgroups = await cancelHeld("#submission-detail-body .cancel-submission-btn");
  await cleared("al cancelar después de abrir la edición");
  assert((await inert()).every(Boolean), "mientras se actualizan los subgrupos el formulario debía estar bloqueado");
  await openApp("Tratamiento estad", L_VALUE);
  await page.selectOption("#group-select", first);
  await loaded();
  await page.selectOption("#subgroup-select", "4");
  await page.waitForFunction(() => !document.querySelector("#measurement-fields").inert);
  await page.fill(COMMENT, "mientras tanto");
  const listed = page.waitForResponse(/\/api\/submissions$/);
  releaseSubgroups();
  await listed;
  await page.waitForLoadState("networkidle");
  const meanwhile = await page.evaluate(() => ["#group-select", "#practice-select", "#subgroup-select", "#student-comment"].map((s) => document.querySelector(s).value).join());
  assert(meanwhile === `${first},p1-estadistica,4,mientras tanto`, `debía seguir donde estaba, vi ${meanwhile}`);
  assert(!(await inert()).some(Boolean), "el formulario debía seguir habilitado");
  await page.unroute(ownSubgroupsUrl);
  await page.selectOption("#group-select", second);
  await loaded();
  await openOscilador();
  const later = await field("Vaivén").evaluateAll((inputs) => inputs.map((i) => Number(i.value)));
  assert(JSON.stringify(later) === JSON.stringify(timed.measurements[0].values), `al volver debían verse las lecturas de la entrega cancelada, vi ${later}`);
  await assignerContext.close();
});
