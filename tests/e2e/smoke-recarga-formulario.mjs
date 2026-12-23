import { STUDENT, addStudentToSecondGroup, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8237";
const L_VALUE = '.measurement-row--given:has-text("Longitud") .measure-given-value';
const COMMENT = "#student-comment";

await withE2E({ port: PORT, dbName: "quantify-recarga-formulario.db" }, async ({ login }) => {
  await addStudentToSecondGroup(login);
  const { page } = await login(STUDENT, "estudiante");
  await page.waitForLoadState("networkidle");

  let held = null;
  let fail = false;
  await page.route(/\/api\/practices\/[^/]+\/definition/, async (route) => {
    if (held) await held.promise;
    if (fail) await route.fulfill({ status: 500, contentType: "application/json", body: '{"error":"No se pudo cargar"}' });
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

  step("estudiante: mientras carga no se puede escribir");
  assert((await inert()).every(Boolean), `el formulario debía estar bloqueado: ${await inert()}`);
  await release();
  assert(!(await inert()).some(Boolean), "al terminar de cargar debía poder escribirse");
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
  assert(!(await inert()).some(Boolean), "después del error no debía quedar bloqueado");
  fail = false;
  await nav("Tratamiento estad");
  await page.waitForSelector(L_VALUE);
  await loaded();
  await expect("444", "cuatro", "después de un error de carga");
});
