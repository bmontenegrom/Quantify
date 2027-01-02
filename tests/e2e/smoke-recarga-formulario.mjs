import { ADMIN, STUDENT, TEACHER, addStudentToSecondGroup, apiPost, assert, step, watchAlerts, withE2E } from "./lib.mjs";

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

  step("estudiante: los intervalos del histograma no pasan de 40, ni al escribirlos ni en un borrador guardado");
  await chrono.locator(".chrono-reset").click();
  await chrono.locator(".chrono-start").click();
  for (let i = 0; i < 4; i++) {
    await page.waitForTimeout(60 + 40 * i);
    await chrono.locator(".chrono-mark").click();
  }
  await chrono.locator(".chrono-stop").click();
  const bins = page.locator(".hist-bins").first();
  const readingsShown = () => page.locator(".series-point-value").allTextContents();
  const timesTaken = await readingsShown();
  assert(timesTaken.length === 2, `debía haber 2 lecturas, vi ${timesTaken}`);
  const binsShow = async (when) => {
    const seen = [await bins.inputValue(), await page.locator(".hist-bar").count(), (await readingsShown()).join()];
    assert(seen.join("|") === `40|40|${timesTaken}`, `${when}: debía haber 40 intervalos y las mismas lecturas, vi ${seen.join("|")}`);
  };
  await bins.fill("200000");
  await bins.dispatchEvent("change");
  await binsShow("al escribir 200000");
  await page.waitForTimeout(500);
  await page.reload();
  await openApp("Tratamiento estad", L_VALUE);
  await binsShow("al recargar");
  const enlarged = await page.evaluate(() => {
    let count = 0;
    for (const key of Object.keys(localStorage).filter((k) => k.startsWith("quantify-draft:"))) {
      const draft = JSON.parse(localStorage.getItem(key));
      for (const saved of Object.values(draft.chrono ?? {})) {
        if (saved.bins !== 40) continue;
        saved.bins = 200000;
        count += 1;
      }
      localStorage.setItem(key, JSON.stringify(draft));
    }
    return count;
  });
  assert(enlarged === 1, `debía haber un solo borrador con 40 intervalos, vi ${enlarged}`);
  await page.reload();
  await openApp("Tratamiento estad", L_VALUE);
  await binsShow("con 200000 en el borrador");

  step("estudiante: después de cambiar los intervalos, el primer clic en «descartar» o «restaurar» funciona y las flechas se pueden repetir");
  await chrono.locator(".chrono-reset").click();
  await chrono.locator(".chrono-start").click();
  for (let i = 0; i < 8; i++) {
    await page.waitForTimeout(60 + 25 * i);
    await chrono.locator(".chrono-mark").click();
  }
  await chrono.locator(".chrono-stop").click();
  const automatic = await bins.inputValue();
  const toggle = page.locator(".series-point-toggle").first();
  const typeBins = async (text) => {
    await bins.click();
    await page.keyboard.press("Control+A");
    await page.keyboard.press("Delete");
    await page.keyboard.type(text);
  };
  const debugShows = async (value, bars, discarded, when) => {
    const seen = [await bins.inputValue(), await page.locator(".hist-bar").count(), await page.locator(".series-point.discarded").count()];
    assert(seen.join() === [value, bars, discarded].join(), `${when}: debía haber ${value} en el campo, ${bars} intervalos y ${discarded} descartadas, vi ${seen}`);
  };
  await typeBins("7");
  await toggle.click();
  await debugShows(7, 7, 1, "al escribir 7 y descartar");
  await typeBins("9");
  await toggle.click();
  await debugShows(9, 9, 0, "al escribir 9 y restaurar");
  await bins.click();
  for (const value of [10, 11]) {
    await page.keyboard.press("ArrowUp");
    await debugShows(value, value, 0, "con la flecha arriba");
    assert(await bins.evaluate((el) => el === document.activeElement), "la flecha no debía sacar el foco del campo");
  }
  await typeBins("");
  await page.keyboard.press("Tab");
  await debugShows(automatic, Number(automatic), 0, "al vaciar el campo");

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
  const setDefaultGroup = () => page.evaluate(() => fetch("/api/auth/me").then((r) => r.json())).then(({ user }) =>
    apiPost(page, "/api/auth/profile", {
      display_name: user.display_name,
      email: user.email,
      role: user.role,
      default_group_id: second,
      default_subgroup_number: 1,
    }),
  );
  await setDefaultGroup();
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

  step("estudiante: si lo sacan del grupo mientras cancela, el formulario se abre con sus valores y un aviso");
  const { page: groupAdmin, context: groupAdminContext } = await login(ADMIN, "admin");
  const membership = (action) => apiPost(groupAdmin, `/api/academic/groups/${second}/members${action}`, { user_id: studentId });
  const denied = page.locator("#measurement-fields [data-form-notice]");
  const deniedCount = async (expected, when) => {
    assert((await page.locator("[data-form-retry]").count()) === 0, `${when}: no debía ofrecer «Reintentar»`);
    assert((await denied.count()) === expected, `${when}: debía haber ${expected} avisos, vi ${await denied.count()}`);
  };
  const answered = (query, status, action) => Promise.all([
    page.waitForResponse((r) => existing.test(r.url()) && r.url().includes(query)),
    action(),
  ]).then(([response]) => assert(response.status() === status, `la consulta con ${query} debía responder ${status}, vi ${response.status()}`));
  const formOrError = () => page.waitForFunction(() => document.querySelector("#measurement-fields").dataset.practiceId || document.querySelector("[data-form-retry]"));
  const clearFiltros = () => page.evaluate(() => Object.keys(localStorage).filter((k) => k.endsWith(":filtros")).forEach((k) => localStorage.removeItem(k)));
  await apiPost(page, `/api/academic/groups/${second}/practice-subgroup`, { practice_id: "filtros", subgroup_number: 1 });
  await apiPost(page, "/api/submissions/form", { ...sent, group_id: second });
  await clearFiltros();
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await loaded();
  await openFiltros();
  const ownReport = /\/api\/submissions\/[^/]+\?attachments=/;
  await page.route(ownReport, async (route) => {
    await membership("/remove");
    await route.continue();
  });
  const alerts = await watchAlerts(page);
  await answered(`group_id=${second}`, 403, () => page.click("#submission-detail-body .cancel-submission-btn"));
  await formOrError();
  await page.waitForFunction(() => !document.querySelector("#measurement-fields").inert);
  await alerts.once("al cancelar");
  await deniedCount(1, "al cancelar");
  assert(await denied.isVisible(), "el aviso debía verse");
  assert((await denied.textContent()).trim() === "Ya no podés entregar esta práctica en este grupo. Consultá con tu docente.", `vi el aviso "${await denied.textContent()}"`);
  await loaded();
  await same("sin estar en el grupo");
  await page.unroute(ownReport);

  step("estudiante: el grupo que dejó y donde tiene otro informe también abre el formulario con su borrador");
  await membership("");
  await reopen();
  await page.selectOption("#group-select", second);
  await page.waitForFunction((id) => document.querySelector("#measurement-fields").dataset.groupId === id, second);
  await deniedCount(0, "de nuevo en el grupo");
  const pickGroup = async (id, status) => {
    await answered(`group_id=${id}`, status, () => page.selectOption("#group-select", id));
    await formOrError();
    await deniedCount(status === 403 ? 1 : 0, `en el grupo ${id}`);
    await loaded();
  };
  await pickGroup(first, 403);
  await page.fill(COMMENT, "del grupo que dejó");
  await pickGroup(second, 200);
  await same("de nuevo en el grupo");
  await pickGroup(first, 403);
  assert((await page.inputValue(COMMENT)) === "del grupo que dejó", "debía volver el borrador del grupo que dejó");
  await pickGroup(second, 200);

  step("estudiante: si lo sacan del grupo con el formulario abierto, al cambiar de subgrupo sigue igual con un solo aviso");
  const recheck = (number, status) => answered(`subgroup_number=${number}`, status, () => page.selectOption("#subgroup-select", number));
  await page.locator(".series-table").evaluate((el) => (el.dataset.same = "1"));
  await membership("/remove");
  await recheck("2", 403);
  await denied.waitFor();
  await recheck("3", 403);
  await page.waitForFunction(() => !document.querySelector("#measurement-fields").inert);
  await page.waitForTimeout(100);
  await deniedCount(1, "al cambiar dos veces de subgrupo");
  await membership("");
  await recheck("2", 200);
  await denied.waitFor({ state: "detached" });
  assert((await page.locator(".series-table").getAttribute("data-same")) === "1", "no debía rehacer el formulario");
  await same("al cambiar de subgrupo");
  await setDefaultGroup();
  await groupAdminContext.close();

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
  await correctedShows(["5.6", `6.6 | ${changed("6 m")} / 7`, "9.81", `7.2 | ${changed("7300,1 kg/m³")}`, `2,5 N | ${changed("2 N")}`, "1.5", "3", "1", "4.2"], "con campos cambiados");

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

  step("docente: publica prácticas para cambiarles la unidad");
  const { page: editor } = await login(TEACHER, "docente");
  const publish = async (id, name, kind, quantities, setup) => {
    await apiPost(editor, "/api/practices", { name, analysis_kind: kind });
    await setup?.();
    for (const [symbol, body] of Object.entries(quantities)) {
      quantities[symbol] = { symbol, unit: "m", repeated: false, input_widget: "teclado", optional: true, ...body };
      quantities[symbol].id = (await apiPost(editor, `/api/practices/${id}/quantities`, quantities[symbol])).id;
    }
  };
  const enable = async (id) => {
    await apiPost(editor, `/api/practices/${id}/status`, { status: "publicada" });
    await apiPost(editor, `/api/academic/courses/${sent.course_id}/practices`, { practice_id: id });
  };
  const change = async (id, quantities, changes) => {
    for (const [symbol, extra] of Object.entries(changes)) {
      const { id: quantityId, ...body } = quantities[symbol];
      await apiPost(editor, `/api/practices/${id}/quantities/${quantityId}`, { ...body, ...extra });
    }
  };
  const newVersion = (id) => apiPost(editor, `/api/practices/${id}/versions`, {});
  const units = {
    a: { name: "Largo" },
    b: { name: "Ancho" },
    h: { name: "Hilo", repeated: true },
    s: { name: "Soga", per_determination: true },
    g: { name: "Dato", is_given: true, has_uncertainty: true },
    t: { name: "Temple", unit: "°C", is_given: true, has_uncertainty: true },
    w: { name: "Lapso", unit: "h" },
    d: { name: "Intacta", default_value: 5 },
    q: { name: "Borrada", default_value: 5 },
    c: { name: "Cambiada", default_value: 5 },
    f: { name: "Fija", default_value: 5, is_given: true, fixed: true, has_uncertainty: false },
  };
  await publish("unidades", "Unidades", "estadistico", units, () =>
    apiPost(editor, "/api/practices/unidades/determinations", { determinations: { count: 2, label: "Medida", average: true, display: "bloques" } }),
  );
  const outcome = { symbol: "y", name: "Salida", unit: "m", formula: "a + b", is_final: true };
  const outcomeId = (await apiPost(editor, "/api/practices/unidades/results", outcome)).id;
  await enable("unidades");
  const columns = {
    x: { name: "Avance", per_point: true },
    z: { name: "Altura", per_point: true, repeated: true, replicas_per_point: 2 },
  };
  await publish("puntos", "Puntos", "curva", columns);
  await apiPost(editor, "/api/practices/puntos/curves", { x_formula: "x", y_formula: "z" });
  await enable("puntos");

  const written = (target = page) =>
    target.evaluate(() => {
      const unitOf = (wrap) => wrap.querySelector(".unit-select")?.selectedOptions[0].textContent ?? wrap.querySelector(".replica-unit")?.textContent ?? "";
      const wraps = [...document.querySelectorAll("#measurement-fields :is(.replica-input-wrap, .replica, .series-cell)")];
      const out = {};
      for (const wrap of wraps) {
        const inputs = [...wrap.querySelectorAll('input[type="number"]')];
        const legend = wrap.closest(".measurement-row")?.querySelector("legend").cloneNode(true) ?? null;
        legend?.querySelector(".submission-meta")?.remove();
        const name = legend?.textContent.trim() ?? inputs[0].dataset.quantityId;
        (out[name] ??= []).push(`${inputs.map((i) => i.value).join("+")} ${unitOf(wrap)}`);
      }
      for (const note of document.querySelectorAll("#measurement-fields .measurement-row .warnings")) {
        (out[note.closest(".measurement-row").querySelector("legend").textContent.trim()] ??= []).push(note.textContent);
      }
      return out;
    });
  const writtenShows = async (expected, when, target = page) => {
    const seen = await written(target);
    for (const [name, value] of Object.entries(expected)) {
      assert(JSON.stringify(seen[name]) === JSON.stringify(value), `${when}: en ${name} debía ver ${JSON.stringify(value)}, vi ${JSON.stringify(seen[name])}`);
    }
  };
  const openUnidades = () => openApp("Unidades", '.measurement-row:has-text("Largo")');
  const openPuntos = () => openApp("Puntos", ".series-table");
  const reloadIn = async (open) => {
    await page.waitForTimeout(500);
    await page.reload();
    await open();
  };
  const unitOf = (name, index = 0) => page.locator(`.measurement-row:has-text("${name}") .unit-select`).nth(index);

  step("estudiante: escribe en metros, con distintas unidades elegidas");
  await page.reload();
  await openUnidades();
  await field("Largo").fill("0.12");
  await unitOf("Ancho").selectOption({ label: "cm" });
  await field("Ancho").fill("30");
  await field("Hilo").fill("0.7");
  await page.click('.measurement-row:has-text("Hilo") .add-replica');
  await field("Hilo").nth(1).fill("8");
  await unitOf("Hilo", 1).selectOption({ label: "mm" });
  await field("Soga").nth(0).fill("0.07");
  await field("Soga").nth(1).fill("9");
  await unitOf("Soga", 1).selectOption({ label: "cm" });
  await field("Dato", ".measure-given-value").fill("2");
  await field("Dato", ".measure-given-u").fill("0.1");
  await field("Temple", ".measure-given-value").fill("20.1");
  await field("Temple", ".measure-given-u").fill("0.5");
  await field("Lapso").fill("7");
  await unitOf("Lapso").selectOption({ label: "min" });
  await field("Borrada").fill("");
  await field("Salida", ".final-result-value").fill("0.42");
  await field("Salida", ".final-result-u").fill("0.01");
  const own1 = {
    Largo: ["0.12 m"],
    Ancho: ["30 cm"],
    Hilo: ["0.7 m", "8 mm"],
    Soga: ["0.07 m", "9 cm"],
    Dato: ["2 m", "0.1 m"],
    Temple: ["20.1 °C", "0.5 °C"],
    Lapso: ["7 min"],
    y: ["0.42 m", "0.01 m"],
  };
  await writtenShows({ ...own1, Intacta: ["5 m"], Borrada: [" m"], Cambiada: ["5 m"] }, "antes de cambiar la unidad");
  await page.waitForTimeout(500);

  step("estudiante: si el docente cambia la unidad, ve el número y la unidad que escribió");
  const inCm = {
    ...Object.fromEntries(["a", "b", "h", "s", "g"].map((symbol) => [symbol, { unit: "cm" }])),
    t: { unit: "K" },
    w: { unit: "s" },
    d: { unit: "cm", default_value: 500 },
    q: { unit: "cm", default_value: 500 },
    c: { unit: "cm", default_value: 600 },
    f: { unit: "cm", default_value: 500 },
  };
  const toCm = async () => {
    await change("unidades", units, inCm);
    await apiPost(editor, `/api/practices/unidades/results/${outcomeId}`, { ...outcome, unit: "cm" });
    await newVersion("unidades");
  };
  const toMeters = async () => {
    await change("unidades", units, Object.fromEntries(Object.keys(units).map((symbol) => [symbol, {}])));
    await apiPost(editor, `/api/practices/unidades/results/${outcomeId}`, outcome);
    await newVersion("unidades");
  };
  await toCm();
  await reloadIn(openUnidades);
  await writtenShows(
    { ...own1, Intacta: ["500 cm"], Borrada: [" cm"], Cambiada: ["600 cm", changed("5 m")] },
    "con la unidad cambiada",
  );
  assert((await page.locator('.measurement-row:has-text("Fija") .warnings').count()) === 0, "un dato fijo que vale lo mismo no debía llevar aviso");
  await reloadIn(openUnidades);
  await writtenShows({ ...own1, Intacta: ["500 cm"], Borrada: [" cm"] }, "al recargar sin tocar nada");
  await page.fill(COMMENT, "guardar de nuevo");
  await reloadIn(openUnidades);
  await writtenShows({ ...own1, Intacta: ["500 cm"], Borrada: [" cm"], Cambiada: ["600 cm", changed("5 m")] }, "al recargar después de guardar");

  step("estudiante: al entregar se manda el valor físico que escribió");
  if (!(await page.inputValue("#subgroup-select"))) await page.selectOption("#subgroup-select", "3");
  await page.waitForLoadState("networkidle");
  const submitUnidades = async () => {
    const request = page.waitForRequest(formUrl);
    await page.click("#submit-button");
    const body = (await request).postDataJSON();
    await page.waitForSelector("#latest-result .cancel-submission-btn", { timeout: 10_000 });
    return body;
  };
  const physical = (body) =>
    JSON.stringify(
      Object.fromEntries(
        ["a", "b", "h", "s", "g", "t", "w", "d", "q"].map((symbol) => {
          const m = body.measurements.find((item) => item.quantity_id === units[symbol].id);
          return [symbol, [m.operator_replicas ?? m.values, m.given_u]];
        }).concat([["y", body.student_results.map((r) => [r.value, r.u_expanded])]]),
      ),
    );
  const sentCm = physical(await submitUnidades());
  const expectedCm = JSON.stringify({
    a: [[12], null],
    b: [[30], null],
    h: [[70, 0.8], null],
    s: [[[7], [9]], null],
    g: [[200], 10],
    t: [[293.25], 0.5],
    w: [[420], null],
    d: [[500], null],
    q: [[], null],
    y: [[42, 1]],
  });
  assert(sentCm === expectedCm, `debía entregarse ${expectedCm}, vi ${sentCm}`);

  step("estudiante: al cancelar, los valores vuelven en la unidad en la que entregó");
  await toMeters();
  const cancelUnidades = () => page.click("#latest-result .cancel-submission-btn");
  const unidadesLoaded = () =>
    page.waitForFunction(
      () => document.querySelector("#latest-result").classList.contains("hidden") && document.querySelector("#measurement-fields").dataset.practiceId === "unidades",
      null,
      { timeout: 10_000 },
    );
  const definitionUrl = /\/api\/submissions\/[^/]+\/definition/;
  await page.route(definitionUrl, (route) => route.fulfill({ status: 500, json: { error: "Falla al leer la entrega" } }));
  const deleted = deletes.length;
  const askedBefore = warnings.length;
  await cancelUnidades();
  await page.waitForSelector('#latest-result .edit-banner-status:has-text("Falla al leer la entrega")', { timeout: 10_000 });
  assert(deletes.length === deleted && warnings.length === askedBefore, "si no se pueden leer las unidades no debía pedir confirmación ni borrar");
  assert((await page.evaluate(() => fetch("/api/submissions").then((r) => r.json()))).some((s) => s.practice_id === "unidades"), "la entrega debía seguir");
  await page.unroute(definitionUrl);
  await cancelUnidades();
  await unidadesLoaded();
  const back = {
    Largo: ["12 cm"],
    Ancho: ["30 cm"],
    Hilo: ["70 cm", "0.8 cm"],
    Soga: ["7 cm", "9 cm"],
    Dato: ["200 cm", "10 cm"],
    Temple: ["293.25 K", "0.5 K"],
    Lapso: ["420 s"],
    Intacta: ["500 cm"],
    Borrada: [" m"],
    y: ["42 cm", "1 cm"],
  };
  await writtenShows(back, "al cancelar");
  await reloadIn(openUnidades);
  await writtenShows(back, "al recargar después de cancelar");

  step("estudiante: un borrador del formato anterior sigue abriendo");
  await page.evaluate(() => {
    const key = Object.keys(localStorage).find((k) => k.endsWith(":unidades"));
    const { inputUnits, ...draft } = JSON.parse(localStorage.getItem(key));
    localStorage.setItem(key, JSON.stringify({ ...draft, units: { "x|v|0": 1 } }));
  });
  await page.reload();
  await openUnidades();
  await writtenShows({ Dato: ["200 m", "10 m"], Largo: ["12 m"] }, "con un borrador del formato anterior");

  step("estudiante: en la tabla de puntos cada celda conserva su unidad");
  await openPuntos();
  const cell = (row, column) => page.locator(".series-row").nth(row).locator(".series-cell").nth(column);
  const fillCell = async (row, column, values, unit) => {
    for (const [i, value] of values.entries()) await cell(row, column).locator("input").nth(i).fill(value);
    if (unit) await cell(row, column).locator(".unit-select").selectOption({ label: unit });
  };
  await fillCell(0, 0, ["0.1"]);
  await fillCell(0, 1, ["0.7", "0.8"]);
  await fillCell(1, 0, ["20"], "cm");
  await fillCell(1, 1, ["900", ""], "mm");
  await fillCell(2, 0, ["0.3"]);
  await page.waitForTimeout(500);
  await change("puntos", columns, { x: { unit: "cm" }, z: { unit: "cm" } });
  await newVersion("puntos");
  const cells = { [columns.x.id]: ["0.1 m", "20 cm", "0.3 m"], [columns.z.id]: ["0.7+0.8 m", "900+ mm", "+ cm"] };
  for (const when of ["con la unidad cambiada", "al recargar otra vez"]) {
    await reloadIn(openPuntos);
    await writtenShows(cells, `en la tabla, ${when}`);
    await page.fill(COMMENT, when);
  }
  const series = await page.evaluate(() => import("/forms.js").then((m) => m.collectMeasurements()));
  const seriesSent = JSON.stringify([series[0].values, series[1].point_replicas]);
  assert(seriesSent === "[[10,20],[[70,80],[90]]]", `la tabla debía entregarse en cm, vi ${seriesSent}`);

  step("docente: publica prácticas para cambiarles la unidad por otra que no se puede elegir");
  const lost = {
    a: { name: "Largo" },
    h: { name: "Hilo", repeated: true },
    g: { name: "Dato", is_given: true, has_uncertainty: true },
    s: { name: "Soga", per_determination: true },
    v: { name: "Vacia" },
    n: { name: "Pura", unit: "" },
    o: { name: "Quita" },
    p: { name: "Pesa", default_value: 5 },
    q: { name: "Sacada", default_value: 4 },
    l: { name: "Tapa", default_value: 6, per_determination: true },
    f: { name: "Fija", default_value: 2, is_given: true, fixed: true, has_uncertainty: false },
    b: { name: "Barra", default_value: 5 },
    i: { name: "Varilla", default_value: 7, quantity: "longitud" },
    j: { name: "Ojo", default_value: 7, quantity: "longitud" },
    r: { name: "Rapidez", unit: "cm/s" },
    k: { name: "Lenta", unit: "mm/s" },
    d: { name: "Decimo", unit: "dm" },
    c: { name: "Centimo", unit: "dm" },
    m: { name: "Intacta", unit: "dm", default_value: 5 },
    u: { name: "Solo", is_given: true, has_uncertainty: true },
    w: { name: "Margen", is_given: true, has_uncertainty: true },
    x: { name: "Nada", default_value: 5 },
    aa: { name: "Nulo", default_value: 5, is_given: true, has_uncertainty: true },
    bb: { name: "Hueco", default_value: 5, per_determination: true },
    cc: { name: "Corto", default_value: 5 },
    dd: { name: "Ranura", unit: "cm", is_given: true, has_uncertainty: false },
    ee: { name: "Casilla", unit: "dm", is_given: true, has_uncertainty: false },
  };
  await publish("avisos", "Avisos", "estadistico", lost, () =>
    apiPost(editor, "/api/practices/avisos/determinations", { determinations: { count: 2, label: "Medida", average: false, display: "pestanas" } }),
  );
  const finals = [
    { symbol: "y", name: "Salida", unit: "m", formula: "a + v", is_final: true },
    { symbol: "z", name: "Temple", unit: "°C", formula: "a + v", is_final: true },
  ];
  for (const final of finals) final.id = (await apiPost(editor, "/api/practices/avisos/results", final)).id;
  const changeFinals = async (units) => {
    for (const [i, { id, ...body }] of finals.entries()) await apiPost(editor, `/api/practices/avisos/results/${id}`, { ...body, unit: units[i] });
  };
  await enable("avisos");

  const notes = (target = page) =>
    target.evaluate(() =>
      [...document.querySelectorAll("#measurement-fields .warnings")]
        .map((p) => {
          const name = p.closest(".measurement-row")?.querySelector("legend").textContent.trim().split(" ")[0];
          return name ? `${name} | ${p.textContent}` : p.textContent;
        })
        .sort(),
    );
  const notesShow = async (expected, when, target = page) => {
    const seen = await notes(target);
    assert(JSON.stringify(seen) === JSON.stringify([...expected].sort()), `${when}: debían verse los avisos ${JSON.stringify([...expected].sort())}, vi ${JSON.stringify(seen)}`);
  };
  const openAvisos = () => openApp("Avisos", '.measurement-row:has-text("Largo")');
  const toKg = (text) => `Tu docente cambió la unidad de m a kg. Habías escrito ${text}.`;

  step("estudiante: si la unidad anterior no se puede elegir, el campo queda vacío y un aviso dice lo que había escrito");
  await page.reload();
  await openAvisos();
  await field("Largo").fill("0.7");
  await field("Hilo").fill("70");
  await unitOf("Hilo").selectOption({ label: "cm" });
  for (const value of ["80", "90"]) {
    await page.click('.measurement-row:has-text("Hilo") .add-replica');
    await field("Hilo").last().fill(value);
  }
  await field("Dato", ".measure-given-value").fill("0.7");
  await field("Dato", ".measure-given-u").fill("0.1");
  await field("Soga").first().fill("0.3");
  await page.click('[data-det-tabs] [data-determination="1"]');
  await field("Soga").nth(1).fill("40");
  await unitOf("Soga", 1).selectOption({ label: "cm" });
  await page.click('[data-det-tabs] [data-determination="0"]');
  await field("Pura").fill("0.7");
  await field("Quita").fill("0.7");
  const instrument = page.locator('.measurement-row:has-text("Varilla") .measure-instrument');
  await instrument.selectOption({ index: 1 });
  await field("Rapidez").fill("12");
  await field("Lenta").fill("8");
  await unitOf("Lenta").selectOption({ label: "µm/s" });
  await field("Decimo").fill("7");
  await field("Centimo").fill("9");
  await unitOf("Centimo").selectOption({ label: "mm" });
  await field("Solo", ".measure-given-value").fill("0.12");
  await field("Margen", ".measure-given-u").fill("20");
  await unitOf("Margen", 1).selectOption({ label: "mm" });
  await field("Salida", ".final-result-value").fill("0.42");
  await field("Salida", ".final-result-u").fill("0.01");
  await field("Temple", ".final-result-value").fill("20");
  await field("Nada").fill("");
  await field("Nulo", ".measure-given-value").fill("");
  await field("Hueco").first().fill("");
  await field("Corto").fill("");
  await field("Ranura", ".measure-given-value").fill("30");
  await unitOf("Ranura").selectOption({ label: "mm" });
  await field("Casilla", ".measure-given-value").fill("0.3");
  await page.fill(COMMENT, "sigue acá");
  await page.waitForTimeout(500);
  const kg = Object.fromEntries(["a", "h", "g", "s", "v", "n", "x", "aa", "bb"].map((symbol) => [symbol, { unit: "kg" }]));
  await change("avisos", lost, {
    ...kg,
    o: { unit: "" },
    p: { default_value: 5.5 },
    q: { default_value: null },
    l: { default_value: 6.5 },
    f: { default_value: 2.5 },
    b: { unit: "kg", default_value: 8 },
    i: { default_value: 7.5 },
    j: { default_value: 7.5 },
    r: { unit: "m/s" },
    k: { unit: "m/s" },
    d: { unit: "cm" },
    c: { unit: "cm" },
    m: { unit: "cm", default_value: 50 },
    u: { unit: "cm" },
    w: { unit: "cm" },
    cc: { unit: "cm" },
    dd: { slot_count: 10 },
    ee: { unit: "cm", slot_count: 10 },
  });
  await changeFinals(["kg", "K"]);
  await newVersion("avisos");
  const lostNotes = {
    a: `Largo | ${toKg("0,7 m")}`,
    h: `Hilo | ${toKg("70; 80 y 90 cm")}`,
    g: `Dato | ${toKg("0,7 ± 0,1 m")}`,
    s1: `Soga | ${toKg("0,3 m")}`,
    s2: `Soga | ${toKg("40 cm")}`,
    n: "Pura | Tu docente cambió la unidad: antes no tenía y ahora es kg. Habías escrito 0,7.",
    o: "Quita | Tu docente quitó la unidad. Habías escrito 0,7 m.",
    p: `Pesa | ${changed("5 m")}`,
    q: "Sacada | Tu docente quitó este valor: antes era 4 m.",
    l1: `Tapa | ${changed("6 m")}`,
    l2: `Tapa | ${changed("6 m")}`,
    f: `Fija | ${changed("2 m")}`,
    b: `Barra | ${changed("5 m")}`,
    j: `Ojo | ${changed("7 m")}`,
    bb: `Hueco | ${changed("5 m")}`,
    y: `y | ${toKg("0,42 ± 0,01 m")}`,
    z: "z | Tu docente cambió la unidad de °C a K. Habías escrito 20 °C.",
  };
  const keptUnits = {
    Vacia: [" kg"],
    Varilla: ["7 m"],
    Ojo: ["7.5 m", changed("7 m")],
    Barra: ["8 kg", changed("5 m")],
    Rapidez: ["12 cm/s"],
    Lenta: ["8 µm/s"],
    Decimo: ["7 dm"],
    Centimo: ["9 mm"],
    Intacta: ["50 cm"],
    Solo: ["0.12 m", " m"],
    Margen: [" mm", "20 mm"],
    Nada: [" kg"],
    Nulo: [" kg", " kg"],
    Hueco: [" kg", "5 kg", changed("5 m")],
    Corto: [" cm"],
    Ranura: ["3 cm"],
    Casilla: ["3 cm"],
  };
  const blank = { Largo: [" kg", toKg("0,7 m")], Dato: [" kg", " kg", toKg("0,7 ± 0,1 m")], Quita: [" ", "Tu docente quitó la unidad. Habías escrito 0,7 m."], y: [" kg", " kg"], z: [" K", " K"] };
  const avisosShow = async (when) => {
    await notesShow(Object.values(lostNotes), when);
    await writtenShows({ ...blank, ...keptUnits }, when);
    for (const name of ["Ranura", "Casilla"]) {
      assert((await unitOf(name).count()) === 0, `${when}: ${name} no debía tener selector de unidad`);
      assert(await field(name, ".measure-given-value").evaluate((i) => i.checkValidity()), `${when}: la ranura de ${name} debía ser válida`);
    }
    assert((await page.inputValue(COMMENT)) !== "", `${when}: el comentario debía seguir`);
  };
  await reloadIn(openAvisos);
  await avisosShow("con la unidad cambiada");
  assert((await field("Hilo").evaluateAll((inputs) => inputs.map((i) => i.value).join())) === "", "las réplicas debían quedar vacías");
  assert((await instrument.inputValue()) !== "", "el instrumento elegido debía seguir");

  step("estudiante: los avisos siguen después de escribir en otro campo, también en pestañas que no abrió");
  for (const text of ["uno", "dos"]) {
    await page.fill(COMMENT, text);
    await reloadIn(openAvisos);
    await avisosShow(`al guardar "${text}" y recargar`);
  }
  await page.click('[data-det-tabs] [data-determination="1"]');
  assert(await field("Soga").nth(1).isVisible(), "la segunda medida debía verse");
  await page.click('[data-det-tabs] [data-determination="0"]');
  const collected = await page.evaluate(() => import("/forms.js").then((m) => m.collectMeasurements()));
  const valuesOf = (symbol) => {
    const m = collected.find((item) => item.quantity_id === lost[symbol].id);
    return [m.values[0] ?? null, m.given_u];
  };
  const collectedSeen = JSON.stringify(["r", "k", "d", "c", "m", "u", "w", "i", "a", "dd", "ee"].map(valuesOf));
  assert(
    collectedSeen === "[[0.12,null],[0.000008,null],[70,null],[0.9,null],[50,null],[12,null],[null,2],[7,null],[null,null],[3,null],[3,null]]",
    `debían entregarse los mismos valores físicos, vi ${collectedSeen}`,
  );

  step("estudiante: el aviso se va al editar su campo y no vuelve");
  const editNoted = async (locator, value, ...gone) => {
    await locator.fill(value);
    await locator.blur();
    for (const key of gone) delete lostNotes[key];
  };
  await editNoted(field("Largo"), "3", "a");
  await editNoted(field("Dato", ".measure-given-u"), "0.2");
  await editNoted(field("Hilo").first(), "5");
  await editNoted(field("Soga").first(), "4", "s1");
  await editNoted(field("Pesa"), "5.6", "p");
  await editNoted(field("Sacada"), "4.1", "q");
  await editNoted(field("Tapa").first(), "6.1", "l1");
  await editNoted(field("Salida", ".final-result-value"), "9");
  await notesShow(Object.values(lostNotes), "al editar los campos");
  for (const text of ["tres", "cuatro"]) {
    await reloadIn(openAvisos);
    await notesShow(Object.values(lostNotes), `después de editar, al recargar antes de "${text}"`);
    await page.fill(COMMENT, text);
  }

  step("estudiante: con otro cambio el aviso conserva el valor más viejo, y se va si vuelve el primero");
  await page.waitForTimeout(500);
  const toSeconds = Object.fromEntries(["h", "s", "v", "n"].map((symbol) => [symbol, { unit: "s" }]));
  await change("avisos", lost, { ...toSeconds, l: { default_value: 600, unit: "cm" }, f: { default_value: 2.7 }, b: { unit: "kg", default_value: 9 }, j: { default_value: 7 } });
  await newVersion("avisos");
  await reloadIn(openAvisos);
  for (const key of ["h", "s2"]) lostNotes[key] = lostNotes[key].replace("a kg", "a s");
  lostNotes.n = lostNotes.n.replace("es kg", "es s");
  lostNotes.s1 = "Soga | Tu docente cambió la unidad de kg a s. Habías escrito 4 kg.";
  lostNotes.h2 = "Hilo | Tu docente cambió la unidad de kg a s. Habías escrito 5 kg.";
  for (const key of ["l2", "j"]) delete lostNotes[key];
  await notesShow(Object.values(lostNotes), "después de otro cambio");
  await writtenShows({ Tapa: ["6.1 m", "600 cm"], Ojo: ["7 m"], Barra: ["9 kg", changed("5 m")] }, "después de otro cambio");

  step("estudiante: el aviso de lo que había escrito se va recién cuando volvió a escribir todo");
  await editNoted(field("Hilo").first(), "6", "h2");
  await notesShow(Object.values(lostNotes), "con una de tres réplicas");
  for (const value of ["7", "8"]) {
    await page.click('.measurement-row:has-text("Hilo") .add-replica');
    await editNoted(field("Hilo").last(), value);
    if (value === "7") {
      await reloadIn(openAvisos);
      await notesShow(Object.values(lostNotes), "al recargar con dos de tres réplicas");
    }
  }
  delete lostNotes.h;
  await editNoted(field("Dato", ".measure-given-value"), "2", "g");
  await editNoted(field("Salida", ".final-result-u"), "0.3", "y");
  await notesShow(Object.values(lostNotes), "al volver a escribir todo");
  await reloadIn(openAvisos);
  await notesShow(Object.values(lostNotes), "al recargar con todo escrito");

  step("estudiante: después de entregar no queda ningún aviso, y al cancelar vuelve lo que entregó");
  const fillEmpty = async () => {
    for (const [name, input] of [["Hilo"], ["Soga"], ["Hueco"], ["Pura"], ["Vacia"], ["Quita"], ["Dato", ".measure-given-value"], ["Margen", ".measure-given-value"]]) {
      for (const [i, value] of (await field(name, input).evaluateAll((inputs) => inputs.map((el) => el.value))).entries()) {
        if (value) continue;
        const target = field(name, input).nth(i);
        if (!(await target.isVisible())) await page.click(`[data-det-tabs] [data-determination="${i}"]`);
        await target.fill("2");
      }
    }
    await page.click('[data-det-tabs] [data-determination="0"]');
  };
  await fillEmpty();
  assert((await notes()).length > 0, "antes de entregar debía quedar algún aviso");
  await page.waitForLoadState("networkidle");
  if (!(await page.inputValue("#subgroup-select"))) await page.selectOption("#subgroup-select", "3");
  await page.click("#submit-button");
  await page.waitForSelector("#latest-result .cancel-submission-btn", { timeout: 10_000 });
  await notesShow([], "después de entregar");
  await openUnidades();
  assert(!(await notes()).some((n) => n.includes("unidad de")), "otra práctica no debía mostrar esos avisos");
  await change("avisos", lost, { a: {}, g: {}, x: {}, aa: {} });
  await newVersion("avisos");
  await page.click('.tab.student-only[data-view="submissions"]');
  await page.click('.submission-item:has-text("Avisos")');
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForFunction(() => document.querySelector("#measurement-fields").dataset.practiceId === "avisos", null, { timeout: 10_000 });
  const fromKg = (text) => `Tu docente cambió la unidad de kg a m. Habías escrito ${text}.`;
  const cancelledNotes = [`Largo | ${fromKg("3 kg")}`, `Dato | ${fromKg("2 ± 0,2 kg")}`];
  await notesShow(cancelledNotes, "al cancelar");
  await writtenShows({ Largo: [" m", fromKg("3 kg")], Pesa: ["5.6 m"], Nada: [" m"], Nulo: [" m", " m"], y: ["9 kg", "0.3 kg"] }, "al cancelar");
  await page.fill(COMMENT, "después de cancelar");
  await reloadIn(openAvisos);
  await notesShow(cancelledNotes, "al recargar después de cancelar");
  await writtenShows({ Nada: [" m"], Nulo: [" m", " m"] }, "al recargar después de cancelar");

  step("estudiante: en la tabla, la columna cuya unidad no se puede elegir queda vacía con un aviso abajo");
  const lostColumns = { x: { name: "Avance", per_point: true }, z: { name: "Altura", per_point: true, repeated: true, replicas_per_point: 2 }, t: { name: "Lapso", unit: "s", per_point: true } };
  await publish("columnas", "Columnas", "curva", lostColumns);
  await apiPost(editor, "/api/practices/columnas/curves", { x_formula: "x", y_formula: "z" });
  const pointG = { symbol: "G", name: "Cociente", unit: "m", formula: "x + z" };
  pointG.id = (await apiPost(editor, "/api/practices/columnas/point-results", pointG)).id;
  await enable("columnas");
  await page.reload();
  const openColumnas = () => openApp("Columnas", ".series-table");
  await openColumnas();
  await fillCell(0, 0, ["0.7"]);
  await fillCell(0, 1, ["1", "2"]);
  await fillCell(0, 2, ["5"]);
  await fillCell(2, 0, ["0.8"]);
  await fillCell(2, 1, ["3", ""]);
  const pointInputs = page.locator(".series-point-result");
  await pointInputs.nth(0).fill("1.5");
  await pointInputs.nth(2).fill("2.5");
  await page.waitForTimeout(500);
  await change("columnas", lostColumns, { x: { unit: "kg" }, z: { unit: "kg" } });
  const { id: pointId, ...pointBody } = pointG;
  await apiPost(editor, `/api/practices/columnas/point-results/${pointId}`, { ...pointBody, unit: "cm" });
  await newVersion("columnas");
  const tableShows = async (expectedNotes, expectedCells, when) => {
    const seen = await page.evaluate(() => ({
      notes: [...document.querySelectorAll(".data-table-wrap ~ .warnings")].map((p) => p.textContent),
      cells: [...document.querySelectorAll(".series-row")].map((row) => [...row.querySelectorAll('input[type="number"]')].map((i) => i.value).join()).join(" / "),
    }));
    assert(JSON.stringify(seen) === JSON.stringify({ notes: expectedNotes, cells: expectedCells }), `${when}: debía ver ${JSON.stringify([expectedNotes, expectedCells])}, vi ${JSON.stringify(seen)}`);
  };
  const columnNotes = [
    "Avance: tu docente cambió la unidad de m a kg. Habías escrito 0,7 y 0,8 m.",
    "Altura: tu docente cambió la unidad de m a kg. Habías escrito 1; 2 y 3 m.",
    "Cociente: tu docente cambió la unidad de m a cm. Habías escrito 1,5 y 2,5 m.",
  ];
  for (const text of ["uno", "dos"]) {
    await reloadIn(openColumnas);
    await tableShows(columnNotes, ",,,5, / ,,,, / ,,,,", "con la unidad de las columnas cambiada");
    await page.fill(COMMENT, text);
  }
  await fillCell(1, 0, ["4"]);
  await pointInputs.nth(1).fill("6");
  await pointInputs.nth(1).blur();
  await reloadIn(openColumnas);
  await tableShows(columnNotes, ",,,5, / 4,,,,6 / ,,,,", "con parte de dos columnas escrita");
  await fillCell(0, 0, ["3"]);
  await pointInputs.nth(0).fill("7");
  await pointInputs.nth(0).blur();
  await tableShows([columnNotes[1]], "3,,,5,7 / 4,,,,6 / ,,,,", "con dos columnas escritas");
  await reloadIn(openColumnas);
  await tableShows([columnNotes[1]], "3,,,5,7 / 4,,,,6 / ,,,,", "al recargar con dos columnas escritas");

  step("estudiante: lo que mide el cronómetro se entrega en la unidad de la magnitud");
  const timer = { quantity: "tiempo", repeated: true, input_widget: "cronometro" };
  const timers = {
    a: { name: "Mili", unit: "ms", ...timer },
    b: { name: "Minutero", unit: "min", ...timer },
    c: { name: "Segundero", unit: "s", ...timer },
    d: { name: "Corregido", unit: "s", ...timer },
    f: { name: "Tandas", unit: "ms", ...timer, per_determination: true },
  };
  await publish("cronos", "Cronos", "estadistico", timers, () =>
    apiPost(editor, "/api/practices/cronos/determinations", { determinations: { count: 2, label: "Medida", average: true, display: "bloques" } }),
  );
  await apiPost(editor, "/api/practices/cronos/results", { symbol: "y", name: "Salida", unit: "s", formula: "c", is_final: true });
  await enable("cronos");
  const openCronos = () => openApp("Cronos", '.measurement-row:has-text("Mili")');
  await page.reload();
  await openCronos();
  await page.fill(COMMENT, "con marcas");
  await page.waitForTimeout(500);
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await loaded();
  await page.evaluate((keys) => {
    const key = Object.keys(localStorage).find((k) => k.endsWith(":cronos"));
    const draft = JSON.parse(localStorage.getItem(key));
    const saved = { marks: [1000, 2500, 3000, 5500, 6000, 9250], startedAt: 1000, stoppedAt: 9500, mode: "periodo", discarded: [2], bins: 0 };
    draft.chrono = Object.fromEntries(keys.map((k) => [k, saved]));
    localStorage.setItem(key, JSON.stringify(draft));
  }, Object.values(timers).flatMap(({ id, per_determination }) => (per_determination ? [`${id}#0`, `${id}#1`] : [id])));
  const timedNow = () =>
    page.evaluate(async () => (await import("/forms.js")).collectMeasurements().map((m) => m.operator_replicas ?? m.values));
  const timesShow = async (seen, expected, when) => {
    const rounded = JSON.stringify(seen, (_, v) => (typeof v === "number" ? Number(v.toPrecision(9)) : v));
    assert(rounded === JSON.stringify(expected), `${when}: las lecturas debían ser ${JSON.stringify(expected)}, vi ${rounded}`);
  };
  const ms = [1500, 2500];
  const inMinutes = [0.025, 0.0416666667];
  const tandas = [ms, ms];
  await openCronos();
  await timesShow(await timedNow(), [tandas, ms, inMinutes, [1.5, 2.5], [1.5, 2.5]], "con marcas en el borrador");
  await page.fill(COMMENT, "otra vez");
  await reloadIn(openCronos);
  await timesShow(await timedNow(), [tandas, ms, inMinutes, [1.5, 2.5], [1.5, 2.5]], "al recargar");
  assert((await page.locator('.measurement-row:has-text("Mili") .chrono-readings-preview').textContent()) === "1.500, 2.500, 3.250 s", "la lista del cronómetro debía decir que está en segundos");

  step("estudiante: si el docente cambia la unidad del cronómetro, se entregan las lecturas en la nueva");
  await change("cronos", timers, { d: { unit: "ms" } });
  await newVersion("cronos");
  for (const when of ["con la unidad cambiada", "al recargar otra vez"]) {
    await page.fill(COMMENT, when);
    await reloadIn(openCronos);
    await timesShow(await timedNow(), [tandas, ms, inMinutes, [1.5, 2.5], ms], when);
  }
  if (!(await page.inputValue("#subgroup-select"))) await page.selectOption("#subgroup-select", "3");
  await page.waitForLoadState("networkidle");
  const timesRequest = page.waitForRequest(formUrl);
  const timesPost = await holdPost(formUrl);
  await page.click("#submit-button");
  const times = (await timesRequest).postDataJSON();
  const takenUrl = /\/api\/submissions\/existing.*subgroup_number=4/;
  await page.route(takenUrl, (route) => route.fulfill({ json: { submission_id: "otra", is_member: false, can_accept: false } }));
  await page.selectOption("#subgroup-select", "4");
  await page.waitForSelector('#measurement-fields:has-text("Este subgrupo ya tiene un informe")');
  timesPost.finish();
  await page.waitForFunction(() => /^(?!Entregando)./.test(document.querySelector("#submit-status").textContent));
  const afterSwitch = await page.textContent("#submit-status");
  assert(afterSwitch === "Entrega guardada", `al pasar durante la entrega a un subgrupo con informe debía ver "Entrega guardada", vi "${afterSwitch}"`);
  await page.unroute(takenUrl);
  await page.unroute(formUrl);
  await timesShow(times.measurements.map((m) => m.operator_replicas ?? m.values), [tandas, ms, inMinutes, [1.5, 2.5], ms], "al entregar");
  const discardedOf = (symbol, suffix = "") => times.meta[`${timers[symbol].id}${suffix}`].discarded;
  await timesShow(
    [discardedOf("a"), discardedOf("b"), discardedOf("c"), discardedOf("d"), discardedOf("f", "#1")],
    [[3250], [0.0541666667], [3.25], [3250], [3250]],
    "las descartadas",
  );
  await page.waitForSelector("#latest-result .cancel-submission-btn", { timeout: 10_000 });
  const discardedIn = (panel) => page.locator(`${panel} .meta-panel .meta-block div`).allTextContents();
  const discardedTitles = async (panel, p = page) => (await p.locator(`${panel} .meta-panel .meta-block strong`).allTextContents()).sort();
  const named = ["Corregido (d)", "Mili (a)", "Minutero (b)", "Segundero (c)", "Tandas (f) — Medida 1", "Tandas (f) — Medida 2"];
  const discardedShow = async (panel, when) => {
    const seen = await discardedIn(panel);
    const expected = ["3250 ms", "0,0541666667 min", "3,25 s", "3250 ms", "3250 ms", "3250 ms"].map((text) => `Puntos descartados (1): ${text}`);
    assert(JSON.stringify(seen.sort()) === JSON.stringify(expected.sort()), `${when}: debían verse las descartadas ${JSON.stringify(expected)}, vi ${JSON.stringify(seen)}`);
    const titles = await discardedTitles(panel);
    assert(JSON.stringify(titles) === JSON.stringify(named), `${when}: los títulos de las descartadas debían ser ${JSON.stringify(named)}, vi ${JSON.stringify(titles)}`);
  };
  await discardedShow("#latest-result", "al entregar");
  const openCronosReport = async () => {
    await page.click('.tab.student-only[data-view="submissions"]');
    await page.click('.submission-item:has-text("Cronos")');
    await page.waitForSelector("#submission-detail-body .cancel-submission-btn");
  };
  await page.route(definitionUrl, (route) => route.fulfill({ status: 500, json: { error: "No se pudo cargar" } }));
  await openCronosReport();
  const unnamed = await discardedTitles("#submission-detail-body");
  const expectedUnnamed = [...Array(4).fill("Magnitud sin nombre"), "Magnitud sin nombre — 1", "Magnitud sin nombre — 2"];
  assert(JSON.stringify(unnamed) === JSON.stringify(expectedUnnamed), `sin la definición, los títulos de las descartadas debían ser ${JSON.stringify(expectedUnnamed)}, vi ${JSON.stringify(unnamed)}`);
  const values = (await discardedIn("#submission-detail-body")).map((text) => text.trim()).sort();
  const expectedValues = ["0,0541666667", "3,25", "3250", "3250", "3250", "3250"].map((text) => `Puntos descartados (1): ${text}`);
  assert(JSON.stringify(values) === JSON.stringify(expectedValues), `sin la definición debían verse las descartadas ${JSON.stringify(expectedValues)}, vi ${JSON.stringify(values)}`);
  await page.unroute(definitionUrl);

  const cronosId = await page.evaluate(async () => (await (await fetch("/api/submissions")).json()).find((s) => s.practice_id === "cronos").id);
  const cronosUrl = `**/api/submissions/${cronosId}`;
  const inParts = async (route) => {
    const response = await route.fetch();
    const body = await response.json();
    const shared = { ...body.analysis, quantities: [], derived: [], determinations: [] };
    await route.fulfill({ response, json: { ...body, analysis: { ...shared, parts: [{ id: "p", title: "Parte", analysis: body.analysis }] } } });
  };
  const badIndex = async (route) => {
    const response = await route.fetch();
    const body = await response.json();
    const meta = { ...body.measurement_meta, [`${timers.f.id}#length`]: { discarded: [1] } };
    await route.fulfill({ response, json: { ...body, measurement_meta: meta } });
  };
  await editor.route(definitionUrl, (route) => route.fulfill({ status: 500, json: { error: "No se pudo cargar" } }));
  for (const [when, handler, expected] of [
    ["con los resultados visibles", (route) => route.continue(), named],
    ["con los resultados en una parte", inParts, named],
    ["con una clave sin número", badIndex, [...named, "Tandas (f)"].sort()],
  ]) {
    await editor.route(cronosUrl, handler);
    await editor.evaluate((id) => import("/submissions.js").then((m) => m.openSubmissionWorkspace(id)), cronosId);
    await editor.waitForSelector("#submission-detail-body .meta-panel", { timeout: 10_000 });
    const titles = await discardedTitles("#submission-detail-body", editor);
    assert(JSON.stringify(titles) === JSON.stringify(expected), `sin la definición y ${when}, los títulos debían ser ${JSON.stringify(expected)}, vi ${JSON.stringify(titles)}`);
    await editor.unroute(cronosUrl);
  }
  await editor.unroute(definitionUrl);
  await openCronosReport();
  await discardedShow("#submission-detail-body", "en el informe");
  await page.click("#submission-detail-body .edit-submission-btn");
  await page.waitForSelector('#practica-title:has-text("Editar")');
  await page.waitForSelector('#measurement-fields .measurement-row:has-text("Mili") .measure-value');
  await loaded();
  await page.fill(COMMENT, "solo cambia el comentario");
  await page.click("#submit-button");
  await page.waitForSelector('#submission-detail-body:has-text("solo cambia el comentario")', { timeout: 10_000 });
  await discardedShow("#submission-detail-body", "al editar solo el comentario");
  await page.click("#submission-detail-body .cancel-submission-btn");
  await page.waitForSelector('#measurement-fields .measurement-row:has-text("Mili") .measure-value', { timeout: 10_000 });
  await loaded();
  await writtenShows(
    { Mili: ["1500 ms", "2500 ms"], Segundero: ["1.5 s", "2.5 s"], Corregido: ["1500 ms", "2500 ms"], Tandas: ["1500 ms", "2500 ms", "1500 ms", "2500 ms"] },
    "al cancelar",
  );
  const minutes = (await written()).Minutero;
  assert(minutes.length === 2 && minutes.every((text, i) => text.endsWith(" min") && Math.abs(parseFloat(text) - inMinutes[i]) < 1e-9), `al cancelar, los minutos debían verse en min, vi ${minutes}`);

  step("docente: al probar el borrador, la unidad que no se puede elegir deja el campo vacío sin aviso");
  const openPreview = async () => {
    await editor.evaluate(() => import("/forms.js").then((m) => m.openDraftPreview("avisos")));
    await editor.waitForSelector("#draft-preview-fill:not([disabled])");
  };
  await openPreview();
  await editor.locator('.measurement-row:has-text("Largo") .measure-value').fill("0.7");
  await change("avisos", lost, { a: { unit: "kg" }, p: { default_value: 5.9 } });
  await editor.evaluate(() => import("/forms.js").then((m) => m.loadSubmissionForm()));
  await editor.waitForSelector("#draft-preview-fill:not([disabled])");
  await writtenShows({ Largo: [" kg"], Pesa: ["5.9 m"] }, "en la prueba del borrador", editor);
  await notesShow([], "en la prueba del borrador", editor);

  step("docente: al probar el borrador, lo escrito conserva su valor si cambia la unidad");
  await editor.evaluate(() => import("/forms.js").then((m) => m.openDraftPreview("unidades")));
  const previewReady = () => editor.waitForSelector("#draft-preview-fill:not([disabled])");
  await previewReady();
  await editor.locator('.measurement-row:has-text("Largo") .measure-value').fill("0.12");
  await editor.locator('.measurement-row:has-text("Ancho") .measure-value').fill("30");
  await editor.locator('.measurement-row:has-text("Ancho") .unit-select').selectOption({ label: "cm" });
  await toCm();
  await editor.evaluate(() => import("/forms.js").then((m) => m.loadSubmissionForm()));
  await previewReady();
  await writtenShows({ Largo: ["0.12 m"], Ancho: ["30 cm"], Intacta: ["500 cm"], Cambiada: ["600 cm"] }, "en la prueba del borrador", editor);
  editor.on("dialog", (dialog) => dialog.accept());
  await editor.click("#draft-preview-fill");
  assert(/^\d.* cm$/.test((await written(editor)).Largo[0]), `los datos de ejemplo debían cargarse en cm, vi ${(await written(editor)).Largo}`);

  step("docente: volver al editor apenas escribe en la tabla de la prueba no muestra ningún error");
  const fall = {
    x: { name: "Avance" },
    z: { name: "Altura" },
    c: { name: "Lapso", unit: "ms", ...timer },
  };
  await publish("caida", "Caida", "estadistico", fall);
  const fallUrl = "/api/practices/caida";
  const fallParts = {};
  for (const [title, symbols] of [["Directa", ["c"]], ["Ajuste", ["x", "z"]]]) {
    const part = fallParts[title] = await apiPost(editor, `${fallUrl}/parts`, { title });
    const section = await apiPost(editor, `${fallUrl}/sections`, { title, part_id: part.id });
    for (const symbol of symbols) await apiPost(editor, `${fallUrl}/quantities/${fall[symbol].id}/section`, { section_id: section.id });
  }
  await apiPost(editor, `${fallUrl}/parts/${fallParts.Directa.id}/determinations`, { determinations: { count: 2, label: "Medida", average: true, display: "bloques" } });
  await change("caida", fall, { c: { per_determination: true } });
  await apiPost(editor, `${fallUrl}/parts/${fallParts.Ajuste.id}/analysis-kind`, { analysis_kind: "regresion_lineal" });
  for (const id of ["puntos", "caida"]) {
    await editor.evaluate((practice) => import("/forms.js").then((m) => m.openDraftPreview(practice)), id);
    await previewReady();
    assert((await editor.locator(".measurement-row--chrono").count()) === (id === "caida" ? 2 : 0), `en ${id} no se ven los cronómetros esperados`);
    await editor.waitForFunction(() => !document.querySelector(".toast"));
    await editor.evaluate(() => {
      const input = document.querySelector(".series-table input");
      input.value = "1";
      input.dispatchEvent(new Event("input", { bubbles: true }));
      document.querySelector("#draft-preview-back").click();
    });
    await editor.waitForTimeout(800);
    const errors = await editor.locator(".toast").allTextContents();
    assert(errors.length === 0, `al volver al editor desde ${id} no debía verse ningún error, vi ${errors}`);
  }
});
