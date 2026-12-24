import { STUDENT, TEACHER, addStudentToSecondGroup, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8195";
const GROUP = "#account-default-group";
const SUBGROUP = "#account-default-subgroup";

await withE2E({ port: PORT, dbName: "quantify-mi-cuenta.db" }, async ({ login }) => {
  await addStudentToSecondGroup(login);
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

  step("estudiante: una vez elegido, su subgrupo queda fijo");
  assert(await page.isDisabled(SUBGROUP), "el selector de subgrupo debía quedar bloqueado");
  assert((await page.locator(SUBGROUP).inputValue()) === "2", "el selector debía mostrar el subgrupo 2");

  step("estudiante: '— sin grupo —' borra el grupo por defecto pero no su subgrupo en ese grupo");
  await page.selectOption(GROUP, "");
  await save();
  user = await me();
  assert(user.default_group_id === null && user.subgroups[group] === 2, `debía borrar solo el grupo: ${JSON.stringify(user)}`);

  step("estudiante: al volver a elegir el grupo aparece su subgrupo guardado");
  await page.selectOption(GROUP, group);
  assert((await page.locator(SUBGROUP).inputValue()) === "2", "el selector debía mostrar el subgrupo 2");

  step("estudiante: le pone nombre a su subgrupo y el selector lo muestra");
  await page.fill("#account-subgroup-name", "Los Ohmios");
  await save();
  const label = await page.locator(`${SUBGROUP} option:checked`).textContent();
  assert(label === "2 · Los Ohmios", `el selector debía decir "2 · Los Ohmios" (vi: ${label})`);
  assert((await page.inputValue("#account-subgroup-name")) === "Los Ohmios", "el campo debía conservar el nombre");

  step("estudiante: en otro grupo sin subgrupo elegido, el campo muestra ese subgrupo y no lo que estaba escribiendo");
  const otherGroup = await page.locator(`${GROUP} option:not([value=""]):not([value="${group}"])`).first().getAttribute("value");
  await page.fill("#account-subgroup-name", "Los Voltios");
  await page.selectOption(GROUP, otherGroup);
  assert(!(await page.isDisabled(SUBGROUP)), "en un grupo sin subgrupo elegido, el selector debía estar habilitado");
  await page.selectOption(SUBGROUP, "3");
  assert((await page.inputValue("#account-subgroup-name")) === "", "el campo debía quedar vacío");
  assert(await page.isDisabled("#account-subgroup-name"), "sin guardar el subgrupo, el nombre no se debía poder editar");
  await page.selectOption(GROUP, group);
  assert((await page.inputValue("#account-subgroup-name")) === "Los Ohmios", "al volver al grupo debía verse el nombre de su subgrupo");

  const typeWhileLoading = async (p, who) => {
    const context = "**/api/academic/context";
    const submissions = (r) => new URL(r.url()).pathname === "/api/submissions";
    const held = Promise.withResolvers();
    await p.route(context, async (route) => {
      await held.promise;
      await route.continue();
    });
    const listed = p.waitForResponse(submissions);
    await p.reload();
    await listed;
    await p.click('.tab[data-view="account"]:visible');
    const typed = [`${who} escrito`, `${who}.escrito@quantify.local`];
    await p.fill("#account-display-name", typed[0]);
    await p.fill("#account-email", typed[1]);
    assert((await p.locator(`${GROUP} option:not([value=""])`).count()) === 0, "los cursos todavía no debían haber llegado");
    const started = p.waitForRequest(submissions);
    held.resolve();
    await started;
    const seen = [await p.inputValue("#account-display-name"), await p.inputValue("#account-email")];
    assert(seen.join() === typed.join(), `${who}: al llegar los cursos debía seguir lo escrito, vi ${seen}`);
    await p.unroute(context);
    return typed;
  };

  step("estudiante: lo escrito en «Datos» sigue al llegar los cursos y aparecen sus grupos");
  const [typedName, typedEmail] = await typeWhileLoading(page, "estudiante");
  assert((await page.locator(`${GROUP} option:not([value=""])`).count()) === 2, "debían aparecer los dos grupos sin otro clic");
  const chosen = [await page.inputValue(GROUP), await page.inputValue(SUBGROUP)];
  assert(chosen.join() === `${group},2`, `debían verse el grupo y el subgrupo guardados, vi ${chosen}`);
  await save();
  user = await me();
  assert(user.display_name === typedName && user.email === typedEmail, `debía guardar lo escrito: ${JSON.stringify(user)}`);
  assert(user.default_group_id === group && user.default_subgroup_number === 2, `no debía tocar grupo ni subgrupo: ${JSON.stringify(user)}`);

  step("docente: lo escrito en «Datos» sigue al llegar los cursos");
  const { page: teacher } = await login(TEACHER, "docente");
  await typeWhileLoading(teacher, "docente");
});
