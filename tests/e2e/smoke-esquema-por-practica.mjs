import { join } from "node:path";
import { ADMIN, ARTIFACTS, STUDENT, TEACHER, apiPost, assert, holdRoute, revealFolds, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";
const HELPER = { email: "ayudante@quantify.local", password: "clave-segura" };
const ITEMS_URL = `**/api/grades/courses/${COURSE}/items`;

await withE2E({ port: process.env.E2E_PORT ?? "8241", dbName: "quantify-esquema-por-practica.db" }, async ({ login }) => {
  const { page } = await login(TEACHER, "docente");
  const dialogs = [];
  let accept = true;
  page.on("dialog", (dialog) => {
    dialogs.push(dialog.message());
    return accept ? dialog.accept() : dialog.dismiss();
  });
  const statusIs = (text) => page.waitForFunction((t) => document.querySelector("#grade-status")?.textContent === t, text);
  const field = (name) => page.locator(`#grade-table-form [name="${name}"]`);
  const preview = () => page.locator(".grade-table-preview").innerText();
  const saveButton = page.locator('#grade-table-form button[type="submit"]');
  const openGradebook = async () => {
    await page.click('.tab[data-view="gradebook"]:visible');
    await page.selectOption("#gradebook-course-filter", COURSE);
    await page.waitForSelector("#grade-table-form", { state: "attached" });
  };
  const reopen = async () => {
    await page.reload();
    await page.waitForSelector("#app-shell:not(.hidden)");
    await openGradebook();
    await revealFolds(page, "#grade-table-form");
  };
  const book = () => page.evaluate(async (id) => (await (await fetch("/api/grades")).json()).find((entry) => entry.course.id === id), COURSE);
  const items = async () => (await book()).categories.flatMap((category) => category.items);

  await openGradebook();
  const practices = await page.evaluate(async (id) => {
    const { courses } = await (await fetch("/api/academic/context")).json();
    return courses.find((course) => course.id === id).practices.filter((practice) => practice.status === "publicada");
  }, COURSE);
  assert(practices.length >= 3, "el curso sembrado debía tener al menos tres prácticas publicadas");
  const [first, other] = practices;
  const count = practices.length;

  step("docente: la tabla abre sola en un curso sin esquema");
  assert(await page.locator("#grade-table-form").isVisible(), "la tabla debía estar abierta");
  assert((await page.locator("[data-grade-table-practice]").count()) === count, "una fila por práctica publicada");
  assert(await saveButton.isDisabled(), "sin cambios no se guarda");

  step("docente: arma el esquema con una práctica distinta");
  for (const [name, value] of Object.entries({
    "general.informe": "5", "general.count": "2", "general.points": "2.5", "over.informe": "10",
    [`practice.${first.id}.informe`]: "10", [`practice.${first.id}.count`]: "1", [`practice.${first.id}.points`]: "5",
    "parcial.count": "2", "parcial.points": "20", "examen.points": "15",
  })) await field(name).fill(value);
  assert((await field(`practice.${other.id}.points`).getAttribute("placeholder")) === "2,5", "la celda vacía debía mostrar el valor general");
  const own = (name) => field(name).evaluate((input) => getComputedStyle(input).fontWeight);
  assert((await own(`practice.${first.id}.informe`)) !== (await own(`practice.${other.id}.informe`)), "el valor propio debía distinguirse sin depender del color");
  const total = 10 + 5 + (count - 1) * 10 + 55;
  const created = 2 + (count - 1) * 3 + 3;
  assert((await preview()).includes(`Total del curso: ${total} puntos`), `total inesperado: ${await preview()}`);
  assert((await preview()).includes(`Se crean ${created} ítems.`), `resumen inesperado: ${await preview()}`);

  step("docente: un valor inválido se explica y no se puede guardar");
  await field("examen.points").fill("-1");
  assert((await preview()).includes("Examen: puntos: tiene que ser"), "el problema debía verse como texto");
  assert(await saveButton.isDisabled(), "con problemas no se guarda");
  await field("examen.points").click();
  await page.keyboard.press("Control+A");
  await page.keyboard.type("1e");
  assert(await saveButton.isDisabled(), "un número a medio escribir no se guarda");
  await field("examen.points").fill("15");

  step("docente: lo escrito se conserva al guardar otro formulario");
  await page.selectOption('#grade-category-form select[name="kind"]', "pregunta");
  await page.fill('#grade-category-form input[name="name"]', "Preguntas en clase");
  await page.click('#grade-category-form button[type="submit"]');
  await statusIs("Categoría creada");
  assert(await page.locator("#grade-table-form").isVisible(), "con cambios sin guardar la tabla debía seguir abierta");
  assert((await field("general.informe").inputValue()) === "5", "lo escrito debía conservarse");
  assert((await preview()).includes(`Total del curso: ${total} puntos`), "la vista previa debía recalcularse");
  assert((await preview()).includes("Las preguntas nuevas van a la categoría «Preguntas en clase»"), "debía decir a qué categoría van");

  step("docente: guarda una sola vez aunque insista");
  let puts = 0;
  page.on("request", (request) => {
    if (request.method() === "PUT" && request.url().endsWith("/items")) puts += 1;
  });
  const held = await holdRoute(page, ITEMS_URL);
  await saveButton.click();
  await held.arrived;
  await page.locator("#grade-table-form").evaluate((form) => form.dispatchEvent(new Event("submit", { cancelable: true })));
  assert(await saveButton.isDisabled(), "mientras guarda no se puede volver a enviar");
  await held.release();
  await statusIs("Esquema guardado");
  await page.unroute(ITEMS_URL);
  assert(puts === 1, `debía salir un solo pedido, salieron ${puts}`);
  assert(await page.locator("#grade-table-form").isVisible(), "después de guardar la tabla debía seguir abierta");
  await page.waitForFunction(() => document.activeElement?.matches(".grade-table-fold > summary"));

  step("docente: los ítems aparecen en el editor y en la libreta");
  const editor = (name) => page.locator("[data-item-edit]").filter({ has: page.locator(`input[value="${name}"]`) });
  assert((await page.locator("[data-item-edit]").count()) === created, "el editor debía listar todos los ítems");
  assert((await editor(`Informe – ${first.name}`).locator('[name="weight_points"]').inputValue()) === "10", "la práctica distinta debía valer 10");
  assert((await editor(`Informe – ${other.name}`).locator('[name="weight_points"]').inputValue()) === "5", "las demás debían valer 5");
  assert((await editor(`Informe – ${other.name}`).locator('[name="max_points"]').inputValue()) === "10", "la escala debía ser «Se corrige sobre»");
  assert((await editor(`Pregunta 1 – ${first.name}`).locator('[name="practice_id"]').inputValue()) === first.id, "la pregunta debía quedar vinculada");
  const heads = await page.locator("#teacher-gradebook thead").innerText();
  for (const text of ["Informes", "Preguntas en clase", "Parciales", "Examen", `Pregunta 2 – ${other.name}`, "Parcial 2", "sobre 10 · aporta 5"]) {
    assert(heads.toLowerCase().includes(text.toLowerCase()), `faltaba «${text}» en el encabezado: ${heads}`);
  }

  step("docente: carga una nota, cambia el general y la nota queda");
  const report = (await items()).find((item) => item.name === `Informe – ${other.name}`);
  const card = page.locator("#teacher-gradebook tr[data-grade-card]").filter({ hasText: STUDENT.email });
  const cell = card.locator(`[data-component-id="${report.id}"]`);
  await cell.fill("8");
  await cell.blur();
  await statusIs("Nota guardada");
  await reopen();
  assert((await field("general.informe").inputValue()) === "5", "el general debía salir del esquema guardado");
  assert((await field(`practice.${other.id}.informe`).inputValue()) === "", "la práctica igual al general debía quedar vacía");
  assert(await saveButton.isDisabled(), "abrir no debía generar cambios");
  await field("general.informe").fill("6");
  assert((await preview()).includes(count === 2 ? "Cambia 1 puntaje." : `Cambian ${count - 1} puntajes.`), `resumen inesperado: ${await preview()}`);
  await saveButton.click();
  await statusIs("Esquema guardado");
  assert((await cell.inputValue()) === "8", "la nota debía quedar");
  assert((await card.locator(".grade-total").textContent()).includes(`4,8 / ${total + count - 1}`), `total inesperado: ${await card.locator(".grade-total").textContent()}`);

  step("docente: un informe agregado después se corrige sobre lo mismo que los demás");
  const last = practices.at(-1);
  await editor(`Informe – ${last.name}`).locator("[data-item-delete]").click();
  await statusIs("Ítem borrado");
  await reopen();
  assert((await field("over.informe").inputValue()) === "10", "«Se corrige sobre» debía arrancar con la escala de los informes");
  assert((await field(`practice.${last.id}.informe`).inputValue()) === "0" && (await saveButton.isDisabled()), "abrir no debía generar cambios");
  await field(`practice.${last.id}.informe`).fill("");
  await saveButton.click();
  await statusIs("Esquema guardado");
  const added = (await items()).find((item) => item.name === `Informe – ${last.name}`);
  assert(added.max_points === 10 && added.weight_points === 6, `el informe nuevo debía corregirse sobre 10: ${JSON.stringify(added)}`);

  step("docente: bajar la cantidad no borra ítems");
  await reopen();
  await field("parcial.count").fill("1");
  assert((await preview()).includes("Para quitar ítems usá el esquema de abajo."), "debía explicar cómo quitar ítems");
  assert(await saveButton.isDisabled(), "no debía dejar guardar");
  await field("parcial.count").fill("2");

  step("docente: con cambios sin guardar, borrar un ítem abajo no lo vuelve a crear");
  await field("concepto.points").fill("3");
  await editor(`Pregunta 2 – ${other.name}`).locator("[data-item-delete]").click();
  await statusIs("Ítem borrado");
  assert((await field("concepto.points").inputValue()) === "3", "lo escrito debía conservarse");
  assert((await preview()).includes("Se crea 1 ítem."), `resumen inesperado: ${await preview()}`);

  step("docente: si falla el guardado y también la recarga, ve el error original y lo escrito queda");
  await page.route(ITEMS_URL, (route) => route.fulfill({ status: 400, contentType: "application/json", body: JSON.stringify({ error: "Error de prueba" }) }));
  await page.route("**/api/grades", (route) => route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ error: "Falló la recarga" }) }));
  await saveButton.click();
  await statusIs("Error de prueba");
  await page.waitForFunction(() => !document.querySelector("#grade-table-form fieldset").disabled);
  assert((await field("concepto.points").inputValue()) === "3", "lo escrito debía quedar");
  await page.unroute(ITEMS_URL);
  await page.unroute("**/api/grades");

  step("docente: si otra persona cambió el esquema, ve el aviso, conserva lo escrito y puede volver a guardar");
  const totalNow = async () => Number((await page.locator("[data-grade-table-total]").innerText()).replace(",", "."));
  const totalBefore = await totalNow();
  await page.fill('#grade-category-form input[name="name"]', "Sin guardar");
  const examen = (await items()).find((item) => item.name === "Examen");
  const before = (await items()).length;
  await page.evaluate(async (item) => {
    const { putJson } = await import("/api.js");
    await putJson(`/api/grades/components/${item.id}`, { name: item.name, max_points: item.max_points, weight_points: 16 });
  }, examen);
  await saveButton.click();
  await page.waitForFunction(() => document.querySelector("#grade-status")?.textContent.includes("Revisá la tabla y volvé a guardar"));
  await page.waitForFunction(() => !document.querySelector("#grade-table-form fieldset").disabled);
  assert((await items()).length === before, "no debía guardarse nada");
  assert((await field("concepto.points").inputValue()) === "3" && (await saveButton.isEnabled()), "lo escrito debía quedar para reintentar");
  assert((await page.inputValue('#grade-category-form input[name="name"]')) === "Sin guardar", "lo escrito en otro formulario debía conservarse");
  assert((await field("examen.points").inputValue()) === "16", "la tabla debía mostrar el esquema actual");
  assert((await totalNow()) === totalBefore + 1, "la vista previa debía recalcularse con el esquema actual");
  await saveButton.click();
  await statusIs("Esquema guardado");
  assert((await items()).length === before + 1, "el segundo intento debía crear solo el ítem de concepto");

  step("docente: puntajes distintos en una práctica son de solo lectura");
  await page.evaluate(async (question) => {
    const { postJson } = await import("/api.js");
    await postJson("/api/grades/components", { category_id: question.category_id, name: "Extra", max_points: 10, weight_points: 9, practice_id: question.practice_id });
  }, (await items()).find((item) => item.name === `Pregunta 1 – ${other.name}`));
  await reopen();
  assert((await page.locator(`[data-grade-table-practice="${other.id}"]`).innerText()).includes("Puntajes distintos: se editan abajo"), "debía avisar que se editan abajo");
  assert(!(await field(`practice.${other.id}.count`).count()) && (await saveButton.isDisabled()), "no debía poder editarse ni cambiar nada");

  step("docente: un número a medio escribir vuelve a su valor guardado al redibujar");
  const halfTyped = async (locator) => {
    await locator.click();
    await page.keyboard.press("Control+A");
    await page.keyboard.type("1e");
    assert(await locator.evaluate((input) => input.validity.badInput), "el número debía quedar a medio escribir");
  };
  const reportWeight = editor(`Informe – ${first.name}`).locator('[name="weight_points"]');
  for (const typed of ["", "1234.56"]) {
    await field("general.informe").fill(typed || "6");
    await halfTyped(field(`practice.${first.id}.informe`));
    await halfTyped(reportWeight);
    if (typed) assert((await field(`practice.${other.id}.informe`).getAttribute("placeholder")) === "1234,56", "el valor heredado debía verse sin redondear");
    await page.selectOption('#grade-category-form select[name="kind"]', "otro");
    await page.fill('#grade-category-form input[name="name"]', `Otra${typed}`);
    await page.click('#grade-category-form button[type="submit"]');
    await page.waitForSelector(`[data-category-edit] input[value="Otra${typed}"]`);
    assert((await field(`practice.${first.id}.informe`).inputValue()) === "10", "la celda debía volver a su valor guardado, no al general");
    assert((await reportWeight.inputValue()) === "10", "el aporte del editor debía volver a su valor guardado");
    assert((await field("general.informe").inputValue()) === (typed || "6"), "lo demás escrito debía conservarse");
  }
  await reopen();

  step("docente: a 380 px la página no se desplaza a lo ancho, en claro y en oscuro");
  for (const theme of ["light", "dark"]) {
    await page.evaluate((value) => (document.documentElement.dataset.theme = value), theme);
    for (const width of [1280, 380]) {
      await page.setViewportSize({ width, height: 900 });
      await page.locator(".grade-table-fold").screenshot({ path: join(ARTIFACTS, `esquema-por-practica-${theme}-${width}.png`) });
      const { page: wide, table } = await page.evaluate(() => {
        const root = document.documentElement;
        const wrap = document.querySelector("#grade-table-form .data-table-wrap");
        return { page: root.scrollWidth - root.clientWidth, table: wrap.scrollWidth - wrap.clientWidth };
      });
      assert(wide <= 1, `la página se desborda ${wide}px a ${width}px`);
      if (width === 380) {
        assert(table > 0, "la tabla debía desplazarse dentro de su contenedor");
        const moved = await page.evaluate(() => {
          const wrap = document.querySelector("#grade-table-form .data-table-wrap");
          const head = wrap.querySelector("thead th");
          const start = head.getBoundingClientRect().left;
          wrap.scrollLeft = 80;
          const box = head.getBoundingClientRect();
          const onTop = document.elementFromPoint(box.right - 4, box.top + 10);
          const shift = Math.abs(box.left - start);
          wrap.scrollLeft = 0;
          return { shift, onTop: onTop === head || box.top < 0 || box.top > innerHeight };
        });
        assert(moved.shift <= 1 && moved.onTop, `el encabezado «Práctica» debía quedar fijo: ${JSON.stringify(moved)}`);
      }
    }
  }
  await page.setViewportSize({ width: 1280, height: 900 });

  step("docente: otro formulario guardado mientras se guarda la tabla no deja cambios pendientes");
  const inFlight = await holdRoute(page, ITEMS_URL);
  await field("general.informe").fill("7");
  await saveButton.click();
  await inFlight.arrived;
  await page.selectOption('#grade-category-form select[name="kind"]', "otro");
  await page.fill('#grade-category-form input[name="name"]', "Otros");
  await page.click('#grade-category-form button[type="submit"]');
  await statusIs("Categoría creada");
  assert(await page.locator("#grade-table-form fieldset").evaluate((fieldset) => fieldset.disabled), "la tabla redibujada debía seguir bloqueada");
  await inFlight.release();
  await statusIs("Esquema guardado");
  await page.unroute(ITEMS_URL);
  await page.waitForFunction(() => !document.querySelector("#grade-table-form fieldset").disabled);
  const pending = await page.locator("#grade-table-form").evaluate((form) => [...form.elements].filter((input) => input.name && input.value !== input.defaultValue).map((input) => input.name));
  assert(pending.length === 0, `no debían quedar cambios sin guardar: ${pending}`);
  assert((await field("general.informe").inputValue()) === "7" && (await field(`practice.${other.id}.informe`).inputValue()) === "", "la tabla debía partir del esquema guardado");

  const reloadFailed = "Se guardó, pero no se pudieron actualizar los datos. Recargá la página.";
  const failReload = () => page.route("**/api/grades", (route) => route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ error: "Falló la recarga" }) }));
  step("docente: si una categoría se guarda pero falla la recarga, el aviso dice que se guardó");
  await failReload();
  await page.fill('#grade-category-form input[name="name"]', "Sin recarga");
  await page.click('#grade-category-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelector("#grade-status")?.textContent);
  assert((await page.textContent("#grade-status")) === reloadFailed, `aviso inesperado: ${await page.textContent("#grade-status")}`);
  await page.unroute("**/api/grades");
  assert((await book()).categories.some((category) => category.name === "Sin recarga"), "la categoría debía haberse guardado");

  step("docente: si la tabla se guarda pero falla la recarga, no se puede volver a enviar");
  await reopen();
  await field("concepto.points").fill("4");
  await failReload();
  const putsBefore = puts;
  await saveButton.click();
  await page.waitForFunction(() => document.querySelector("#grade-status")?.textContent);
  assert((await page.textContent("#grade-status")) === reloadFailed, `aviso inesperado: ${await page.textContent("#grade-status")}`);
  const resend = async (when) => {
    await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 100)));
    assert(await saveButton.isDisabled(), `${when}, la tabla debía quedar bloqueada`);
    await page.locator("#grade-table-form").evaluate((form) => form.dispatchEvent(new Event("submit", { cancelable: true })));
    assert(puts === putsBefore + 1, `${when}, no debía salir otro pedido`);
  };
  await resend("sin datos actuales");
  await page.locator("#gradebook-course-filter").dispatchEvent("change");
  await resend("redibujada con los mismos datos");
  await page.unroute("**/api/grades");
  await reopen();
  assert((await field("concepto.points").inputValue()) === "4", "el cambio debía haberse guardado");
  await field("concepto.points").fill("5");
  assert(await saveButton.isEnabled(), "con datos actuales se debía poder guardar");
  await field("concepto.points").fill("4");

  const { page: admin } = await login(ADMIN, "admin");
  step("docente: con resultados publicados pide confirmar");
  await admin.evaluate(async (id) => {
    const { courses } = await (await fetch("/api/academic/context")).json();
    const course = courses.find((entry) => entry.id === id);
    const { postJson } = await import("/api.js");
    await postJson(`/api/academic/courses/${id}`, { ...course, results_published: true });
  }, COURSE);
  await reopen();
  await field("examen.points").fill("20");
  dialogs.length = 0;
  accept = false;
  await saveButton.click();
  await page.waitForFunction(() => !document.querySelector("#grade-table-form fieldset").disabled);
  assert(dialogs.length === 1 && dialogs[0].startsWith("Resultado publicado: los alumnos ven los cambios."), `confirmación inesperada: ${dialogs}`);
  assert((await items()).find((item) => item.name === "Examen").weight_points === 16, "cancelar no debía guardar");
  accept = true;
  await saveButton.click();
  await statusIs("Esquema guardado");
  assert((await items()).find((item) => item.name === "Examen").weight_points === 20, "confirmar debía guardar");

  step("docente que no administra el curso: no ve la tabla");
  const helper = await apiPost(admin, "/api/users", { ...HELPER, display_name: "Ayudante", role: "docente" });
  const institute = await admin.evaluate(async (id) => (await (await fetch("/api/academic/context")).json()).courses.find((course) => course.id === id).institute_id, COURSE);
  await apiPost(admin, `/api/academic/institutes/${institute}/staff`, { user_id: helper.id, manager: false });
  await apiPost(admin, `/api/academic/courses/${COURSE}/staff`, { user_id: helper.id, manager: false });
  const { page: helperPage } = await login(HELPER, "ayudante");
  await helperPage.click('.tab[data-view="gradebook"]:visible');
  await helperPage.waitForSelector("#teacher-gradebook .grade-course");
  assert(!(await helperPage.locator("#grade-table-form").count()), "quien no administra el curso no debía ver la tabla");
});
