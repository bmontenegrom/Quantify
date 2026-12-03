import { TEACHER, STUDENT, assert, step, withE2E } from "./lib.mjs";

await withE2E({ port: process.env.E2E_PORT ?? "8199", dbName: "quantify-nombre-subgrupo.db" }, async ({ login }) => {
  step("docente: nombra el subgrupo 2 del grupo sembrado");
  const { page } = await login(TEACHER, "docente");
  await page.click('.tab[data-view="groups"]:visible');
  await page.click('[data-group-id="fisica-exp-i-grupo-1"]');
  await page.waitForSelector("#group-subgroup-names-form");
  await page.fill('#group-subgroup-names-form input[name="2"]', "Los Ohmios");
  await page.click('#group-subgroup-names-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelector("#group-subgroup-names-form")?.textContent.includes("Nombres guardados"));
  assert((await page.inputValue('#group-subgroup-names-form input[name="2"]')) === "Los Ohmios", "el docente debía ver el nombre guardado");

  step("estudiante: lo ve en el formulario de entrega");
  const { page: sp } = await login(STUDENT, "estudiante");
  await sp.click('#practice-nav-children .nav-child:has-text("Tratamiento estad")');
  await sp.waitForSelector("#subgroup-select option", { state: "attached" });
  await sp.selectOption("#group-select", "fisica-exp-i-grupo-1");
  const options = await sp.locator("#subgroup-select option").allTextContents();
  assert(options.includes("2 · Los Ohmios"), `el selector debía tener "2 · Los Ohmios" (vi: ${options})`);
});
