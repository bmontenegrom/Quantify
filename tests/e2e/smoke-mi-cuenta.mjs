import { STUDENT, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8195";
const GROUP = "#account-default-group";
const SUBGROUP = "#account-default-subgroup";

await withE2E({ port: PORT, dbName: "quantify-mi-cuenta.db" }, async ({ login }) => {
  const { page } = await login(STUDENT, "estudiante");
  const save = async () => {
    await page.click('#account-profile-form button[type="submit"]');
    await page.waitForFunction(() => document.querySelector("#account-status")?.textContent === "Cambios guardados");
    await page.evaluate(() => { document.querySelector("#account-status").textContent = ""; });
  };
  const me = () => page.evaluate(async () => (await (await fetch("/api/auth/me")).json()).user);

  step("estudiante: elige grupo y subgrupo por defecto");
  await page.click('.tab[data-view="account"]:visible');
  const group = await page.locator(`${GROUP} option:not([value=""])`).first().getAttribute("value");
  await page.selectOption(GROUP, group);
  await page.selectOption(SUBGROUP, "2");
  await save();
  let user = await me();
  assert(user.default_group_id === group && user.default_subgroup_number === 2, `debía guardar grupo y subgrupo: ${JSON.stringify(user)}`);

  step("estudiante: cambiar solo el nombre no toca el grupo, aunque no esté en el selector");
  await page.evaluate((sel) => document.querySelector(sel).querySelectorAll('option:not([value=""])').forEach((o) => o.remove()), GROUP);
  await page.fill('#account-profile-form input[name="display_name"]', "Estudiante renombrado");
  await save();
  user = await me();
  assert(user.default_group_id === group && user.default_subgroup_number === 2, `no debía tocar grupo ni subgrupo: ${JSON.stringify(user)}`);

  step("estudiante: '— sin subgrupo —' lo borra");
  await page.selectOption(SUBGROUP, "");
  await save();
  user = await me();
  assert(user.default_group_id === group && user.default_subgroup_number === null, `debía borrar el subgrupo: ${JSON.stringify(user)}`);

  step("estudiante: '— sin grupo —' borra el grupo por defecto pero no su subgrupo en ese grupo");
  await page.selectOption(SUBGROUP, "3");
  await save();
  await page.selectOption(GROUP, "");
  await save();
  user = await me();
  assert(user.default_group_id === null && user.subgroups[group] === 3, `debía borrar solo el grupo: ${JSON.stringify(user)}`);

  step("estudiante: al volver a elegir el grupo aparece su subgrupo guardado");
  await page.selectOption(GROUP, group);
  assert((await page.locator(SUBGROUP).inputValue()) === "3", "el selector debía mostrar el subgrupo 3");

  step("estudiante: le pone nombre a su subgrupo y el selector lo muestra");
  await page.fill("#account-subgroup-name", "Los Ohmios");
  await save();
  const label = await page.locator(`${SUBGROUP} option:checked`).textContent();
  assert(label === "3 · Los Ohmios", `el selector debía decir "3 · Los Ohmios" (vi: ${label})`);
  assert((await page.inputValue("#account-subgroup-name")) === "Los Ohmios", "el campo debía conservar el nombre");

  step("estudiante: cambiar de subgrupo muestra el nombre de ese subgrupo, no lo que estaba escribiendo");
  await page.fill("#account-subgroup-name", "Los Voltios");
  await page.selectOption(SUBGROUP, "2");
  assert((await page.inputValue("#account-subgroup-name")) === "", "el subgrupo 2 no tiene nombre: el campo debía quedar vacío");
  assert(await page.isDisabled("#account-subgroup-name"), "el 2 no es su subgrupo: el nombre no se debía poder editar");
  await page.selectOption(SUBGROUP, "3");
  assert((await page.inputValue("#account-subgroup-name")) === "Los Ohmios", "al volver al 3 debía verse su nombre");
});
