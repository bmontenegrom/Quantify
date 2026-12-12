import { TEACHER, STUDENT, addStudentToSecondGroup, assert, step, withE2E } from "./lib.mjs";

await withE2E({ port: process.env.E2E_PORT ?? "8199", dbName: "quantify-nombre-subgrupo.db" }, async ({ login }) => {
  step("docente: nombra el subgrupo 2 del grupo sembrado");
  const { page } = await login(TEACHER, "docente");
  await page.click('.tab[data-view="groups"]:visible');
  await page.click('[data-group-open][data-group-id="fisica-exp-i-grupo-1"]');
  await page.waitForSelector("#group-subgroup-names-form");
  await page.fill('#group-subgroup-names-form input[name="2"]', "Los Ohmios");
  await page.click('#group-subgroup-names-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelector("#group-subgroup-names-form")?.textContent.includes("Nombres guardados"));
  assert((await page.inputValue('#group-subgroup-names-form input[name="2"]')) === "Los Ohmios", "el docente debía ver el nombre guardado");

  await addStudentToSecondGroup(login);
  step("estudiante: lo ve en el formulario de entrega");
  const { page: sp } = await login(STUDENT, "estudiante");
  await sp.click('#practice-nav-children .nav-child:has-text("Tratamiento estad")');
  await sp.waitForSelector("#subgroup-select option", { state: "attached" });
  await sp.selectOption("#group-select", "fisica-exp-i-grupo-1");
  const options = await sp.locator("#subgroup-select option").allTextContents();
  assert(options.includes("2 · Los Ohmios"), `el selector debía tener "2 · Los Ohmios" (vi: ${options})`);

  step("estudiante: nombrar su subgrupo en Mi cuenta no reinicia el formulario de entrega");
  const groups = await sp.locator("#group-select option").evaluateAll((os) => os.map((o) => o.value).filter(Boolean));
  const other = groups.find((g) => g !== "fisica-exp-i-grupo-1");
  await sp.selectOption("#group-select", other);
  await sp.click('.tab[data-view="account"]:visible');
  const saveAccount = async () => {
    await sp.evaluate(() => { document.querySelector("#account-status").textContent = ""; });
    await sp.click('#account-profile-form button[type="submit"]');
    await sp.waitForFunction(() => document.querySelector("#account-status")?.textContent === "Cambios guardados");
  };
  await sp.selectOption("#account-default-group", "fisica-exp-i-grupo-1");
  await sp.selectOption("#account-default-subgroup", "2");
  assert(await sp.isDisabled("#account-subgroup-name"), "sin guardar el subgrupo como propio, el nombre no se debía poder editar");
  await saveAccount();
  await sp.fill("#account-subgroup-name", "Los Amperes");
  await saveAccount();
  assert((await sp.inputValue("#group-select")) === other, "el formulario de entrega debía conservar el grupo elegido");
  const label = await sp.locator("#account-default-subgroup option:checked").textContent();
  assert(label === "2 · Los Amperes", `Mi cuenta debía mostrar "2 · Los Amperes" (vi: ${label})`);
});
