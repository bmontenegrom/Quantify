import { TEACHER, STUDENT, apiPost, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8201";
const COURSE = "fisica-experimental-i-2026";
const GROUP = "fisica-exp-i-grupo-1";
const column = (n) => `#group-board [data-board-column="${n}"]`;
const cardIn = (n, name) => `${column(n)} .board-card:has-text("${name}")`;

await withE2E({ port: PORT, dbName: "quantify-asignacion.db" }, async ({ login }) => {
  step("docente: crea tres estudiantes y los inscribe en el curso");
  const { page } = await login(TEACHER, "docente");
  for (const name of ["Bruno Prueba", "Carla Prueba", "Diego Prueba"]) {
    const email = `${name.split(" ")[0].toLowerCase()}@quantify.local`;
    const user = await apiPost(page, "/api/users", { email, display_name: name, role: "estudiante", password: "clave-segura" });
    await apiPost(page, `/api/academic/courses/${COURSE}/members`, { user_id: user.id });
  }
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");

  const openGroup = async () => {
    await page.click('.tab[data-view="groups"]:visible');
    await page.click(`[data-group-open][data-group-id="${GROUP}"]`);
    await page.waitForSelector("#group-board");
  };
  const save = async () => {
    await page.click("#group-board [data-board-save]");
    await page.waitForFunction(() => document.querySelector("#group-board [data-board-status]")?.textContent === "Cambios guardados");
  };

  step("docente: agrega los tres al grupo desde el tablero");
  await openGroup();
  await page.fill('#group-subgroup-names-form input[name="1"]', "Borrador");
  await page.selectOption("#group-board [data-board-add-select]", [{ label: "Bruno Prueba" }, { label: "Carla Prueba" }, { label: "Diego Prueba" }]);
  await page.click("#group-board [data-board-add]");
  await page.waitForSelector(cardIn("", "Carla Prueba"));
  assert(await page.locator(cardIn("", "Bruno Prueba")).count(), "Bruno debía quedar sin asignar");
  assert((await page.inputValue('#group-subgroup-names-form input[name="1"]')) === "Borrador", "agregar estudiantes no debía borrar lo escrito en otros formularios");
  assert(await page.locator('#group-members tr:has-text("Diego Prueba")').count(), "Diego debía aparecer en la lista de estudiantes del grupo");

  step("docente: mueve a Bruno con clic y a Carla arrastrando, y guarda");
  await page.check(`${cardIn("", "Bruno Prueba")} input[type="checkbox"]`);
  await page.click(`${column(2)} [data-board-target]`);
  await page.check(`${cardIn("", "Diego Prueba")} input[type="checkbox"]`);
  await page.dragAndDrop(cardIn("", "Carla Prueba"), column(3));
  await page.waitForSelector(cardIn(3, "Carla Prueba"));
  assert(await page.isChecked(`${cardIn("", "Diego Prueba")} input[type="checkbox"]`), "arrastrar a Carla no debía desmarcar a Diego");
  await page.uncheck(`${cardIn("", "Diego Prueba")} input[type="checkbox"]`);
  assert((await page.inputValue('#group-subgroup-names-form input[name="1"]')) === "Borrador", "mover en el tablero no debía borrar lo escrito en otros formularios");
  await save();

  step("docente: 'Repartir' ubica al estudiante sin subgrupo");
  assert(await page.locator(cardIn("", "Diego Prueba")).count(), "Diego debía seguir sin asignar");
  await page.click("#group-board [data-board-distribute]");
  assert(!(await page.locator(`${column("")} .board-card`).count()), "después de repartir no debía quedar nadie sin asignar");
  await save();

  step("docente: al volver a abrir el grupo, lo guardado sigue ahí");
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await openGroup();
  assert(await page.locator(cardIn(2, "Bruno Prueba")).count(), "Bruno debía estar en el subgrupo 2");
  assert(await page.locator(cardIn(3, "Carla Prueba")).count(), "Carla debía estar en el subgrupo 3");

  step("docente: pone a Bruno en el subgrupo 4 solo para una práctica");
  const practice = await page.locator("#group-board [data-board-practice] option:not([value=''])").first().getAttribute("value");
  await page.selectOption("#group-board [data-board-practice]", practice);
  assert(await page.isDisabled("#group-board [data-board-distribute]"), "en una práctica, Repartir debía estar deshabilitado");
  await page.dragAndDrop(cardIn(2, "Bruno Prueba"), column(4));
  await save();
  assert((await page.locator(cardIn(4, "Bruno Prueba")).textContent()).includes("excepción"), "Bruno debía figurar como excepción");

  step("docente: en la práctica, «Sin asignar» devuelve al subgrupo habitual");
  await page.dragAndDrop(cardIn(3, "Carla Prueba"), column(""));
  assert(await page.locator(cardIn(3, "Carla Prueba")).count(), "Carla sin excepción debía quedar en su subgrupo habitual");
  assert(await page.isDisabled("#group-board [data-board-save]"), "mover a Carla a su habitual no era un cambio");
  await page.dragAndDrop(cardIn(4, "Bruno Prueba"), column(""));
  await page.waitForSelector(cardIn(2, "Bruno Prueba"));

  step("docente: con cambios sin guardar, cambiar de vista pide confirmación");
  page.once("dialog", (dialog) => dialog.dismiss());
  await page.selectOption("#group-board [data-board-practice]", "");
  assert((await page.inputValue("#group-board [data-board-practice]")) === practice, "al cancelar debía seguir en la práctica");
  page.once("dialog", (dialog) => dialog.dismiss());
  await page.click("#group-workspace-back");
  assert(await page.locator("#group-board").isVisible(), "al cancelar, «Volver» debía dejar abierto el grupo");
  await save();
  assert(!(await page.locator(cardIn(2, "Bruno Prueba")).textContent()).includes("excepción"), "la excepción de Bruno debía borrarse");

  await page.click("#group-workspace-back");
  await openGroup();
  assert((await page.inputValue("#group-board [data-board-practice]")) === "", "al reabrir el grupo, el tablero debía volver al subgrupo habitual");
  assert(await page.locator(cardIn(2, "Bruno Prueba")).count(), "su subgrupo habitual seguía siendo el 2");

  step("estudiante: ve el subgrupo que le asignó el docente, bloqueado");
  const { page: sp } = await login(STUDENT, "estudiante");
  await sp.click('.tab[data-view="account"]:visible');
  await sp.selectOption("#account-default-group", GROUP);
  const value = await sp.inputValue("#account-default-subgroup");
  assert(value !== "", "el estudiante debía tener un subgrupo asignado");
  assert(await sp.isDisabled("#account-default-subgroup"), "el selector debía estar bloqueado");

  step("estudiante: en el formulario de la práctica tampoco puede cambiar el subgrupo");
  await sp.click("#practice-nav-children .nav-child >> nth=0");
  await sp.waitForSelector("#measurement-fields .measure-given-value");
  await sp.selectOption("#group-select", GROUP);
  assert(await sp.isDisabled("#subgroup-select"), "el subgrupo del formulario debía estar bloqueado");
});
