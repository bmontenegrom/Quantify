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

  step("estudiante: '— sin subgrupo —' lo borra");
  await page.selectOption(SUBGROUP, "");
  await save();
  user = await me();
  assert(user.default_group_id === group && user.default_subgroup_number === null, `debía borrar el subgrupo: ${JSON.stringify(user)}`);

  step("estudiante: '— sin grupo —' lo borra");
  await page.selectOption(GROUP, "");
  await save();
  user = await me();
  assert(user.default_group_id === null, `debía borrar el grupo: ${JSON.stringify(user)}`);
});
