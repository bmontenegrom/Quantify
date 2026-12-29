import { ADMIN, addStudentToSecondGroup, assert, holdRoute, step, withE2E } from "./lib.mjs";

await withE2E({ port: process.env.E2E_PORT ?? "8240", dbName: "quantify-ficha-grupo.db" }, async ({ login }) => {
  const first = await addStudentToSecondGroup(login);
  const { page } = await login(ADMIN, "admin");
  await page.waitForLoadState("networkidle");
  await page.click('.tab[data-view="groups"]:visible');

  const other = await page.locator('#group-directory tr:has(strong:text-is("Grupo 1")) [data-group-open]').first().getAttribute("data-group-id");
  const open = (id) => page.click(`#group-directory [data-group-open][data-group-id="${id}"]`);
  const back = () => page.click("#group-workspace-back");
  const field = (name) => page.locator(`#group-profile-form [name="${name}"]`);
  const subgroup = (number) => page.locator(`#group-subgroup-names-form input[name="${number}"]`);
  const save = () => page.click('#group-profile-form button[type="submit"]');
  const saveNames = () => page.click('#group-subgroup-names-form button[type="submit"]');
  const messages = async () => (await page.locator("#group-workspace .detail-actions .submission-meta").allTextContents()).join("");
  const toasts = () => page.locator(".toast span").allTextContents();
  const clearNotices = () =>
    page.evaluate(() => {
      document.querySelectorAll(".toast").forEach((toast) => toast.remove());
      document.querySelector("#admin-status").textContent = "";
    });
  const refreshed = (text) => page.waitForFunction((t) => document.querySelector("#admin-status").textContent === t, text, { timeout: 10_000 });
  const messageIs = (text) =>
    page.waitForFunction((t) => document.querySelector("#group-profile-form .detail-actions .submission-meta")?.textContent === t, text, { timeout: 10_000 });
  const oneToast = async (text, when) => {
    await page.waitForSelector(".toast", { timeout: 10_000 });
    assert((await toasts()).join("|") === text, `${when}: debía haber un solo aviso, vi ${JSON.stringify(await toasts())}`);
  };
  const noMessage = async (when) => assert((await messages()) === "", `${when}: la ficha abierta no debía mostrar mensajes, vi "${await messages()}"`);
  const storedName = (id) =>
    page.evaluate(async (groupId) => {
      const { courses } = await (await fetch("/api/academic/context")).json();
      return courses.flatMap((course) => course.groups).find((group) => group.id === groupId).name;
    }, id);
  const editUrl = `**/api/academic/groups/${first}`;
  const removeUrl = `**/api/academic/groups/${first}/members/remove`;
  const otherName = await storedName(other);

  step("admin: una edición rechazada después de abrir otro grupo no toca su formulario");
  await open(first);
  await field("name").fill("Rechazado");
  let held = await holdRoute(page, editUrl, "No se pudo guardar");
  await save();
  await held.arrived;
  await back();
  await open(other);
  await held.release();
  await oneToast("No se pudo guardar", "edición rechazada");
  assert((await field("id").inputValue()) === other, "el formulario debía conservar el id de su grupo");
  assert((await field("name").inputValue()) === otherName, `el formulario debía conservar su nombre, vi "${await field("name").inputValue()}"`);
  await noMessage("edición rechazada");
  await field("name").fill("Otro Grupo");
  await save();
  await messageIs("Cambios guardados");
  assert((await storedName(other)) === "Otro Grupo", "debía guardarse el grupo abierto");
  assert((await storedName(first)) === "Grupo 2", `el primer grupo no debía cambiar, vi "${await storedName(first)}"`);
  await back();

  step("admin: una edición aceptada después de abrir otro grupo se guarda sin mensaje en la otra ficha");
  await clearNotices();
  await open(first);
  await field("name").fill("Grupo Dos");
  held = await holdRoute(page, editUrl);
  await save();
  await held.arrived;
  await back();
  await open(other);
  await held.release();
  await refreshed("Grupo actualizado");
  await noMessage("edición aceptada");
  assert((await storedName(first)) === "Grupo Dos", "el primer grupo debía guardarse");
  assert((await toasts()).length === 0, `no debía haber avisos, vi ${JSON.stringify(await toasts())}`);
  await back();

  step("admin: los nombres de subgrupo rechazados no se escriben en el otro grupo y el guardado se recuerda");
  await open(first);
  await subgroup(1).fill("Primero");
  await subgroup(2).fill("Segundo");
  held = await holdRoute(page, `**/api/academic/groups/${first}/subgroups/2/name`, "No se pudo nombrar");
  await saveNames();
  await held.arrived;
  await back();
  await open(other);
  await subgroup(3).fill("Sin guardar");
  await held.release();
  await oneToast("No se pudo nombrar", "nombres rechazados");
  const names = [await subgroup(1).inputValue(), await subgroup(2).inputValue(), await subgroup(3).inputValue()];
  assert(names.join("|") === "||Sin guardar", `los subgrupos del otro grupo no debían cambiar, vi ${JSON.stringify(names)}`);
  await noMessage("nombres rechazados");
  await back();
  await open(first);
  assert((await subgroup(1).inputValue()) === "Primero", "el nombre guardado debía verse al volver a abrir el grupo");
  assert((await subgroup(2).inputValue()) === "", "el nombre rechazado no debía quedar");

  step("admin: los nombres de subgrupo aceptados después de abrir otro grupo tampoco lo tocan");
  await clearNotices();
  await subgroup(2).fill("Segundo");
  held = await holdRoute(page, `**/api/academic/groups/${first}/subgroups/2/name`);
  await saveNames();
  await held.arrived;
  await back();
  await open(other);
  await subgroup(3).fill("Sin guardar");
  const labels = page.waitForResponse((r) => new URL(r.url()).pathname === "/api/submissions");
  await held.release();
  await labels;
  await noMessage("nombres aceptados");
  assert((await subgroup(3).inputValue()) === "Sin guardar", "lo escrito en el otro grupo debía quedar");
  await back();
  await open(first);
  assert((await subgroup(2).inputValue()) === "Segundo", "el nombre guardado debía verse al volver a abrir el grupo");
  await back();

  step("admin: si vuelve a abrir el mismo grupo antes del rechazo, ve el nombre guardado y no el rechazado");
  await clearNotices();
  await open(first);
  await subgroup(3).fill("Tercero");
  await subgroup(4).fill("Cuarto");
  held = await holdRoute(page, `**/api/academic/groups/${first}/subgroups/4/name`, "No se pudo nombrar");
  await saveNames();
  await held.arrived;
  await back();
  await open(first);
  await held.release();
  await oneToast("No se pudo nombrar", "mismo grupo reabierto");
  assert((await subgroup(3).inputValue()) === "Tercero", `el nombre guardado debía verse, vi "${await subgroup(3).inputValue()}"`);
  assert((await subgroup(4).inputValue()) === "", `el nombre rechazado no debía verse, vi "${await subgroup(4).inputValue()}"`);
  await noMessage("mismo grupo reabierto");
  await back();

  step("admin: quitar a un integrante no deja mensajes en el otro grupo");
  for (const error of ["No se pudo quitar", null]) {
    const when = `quitar ${error ? "rechazado" : "aceptado"}`;
    await open(first);
    await clearNotices();
    held = await holdRoute(page, removeUrl, error);
    await page.click("#group-members [data-remove-group-member]");
    await held.arrived;
    await back();
    await open(other);
    await held.release();
    if (error) await oneToast(error, when);
    else await refreshed("Estudiante removido del grupo");
    await noMessage(when);
    await back();
  }
  await open(first);
  assert((await page.locator("#group-members [data-remove-group-member]").count()) === 0, "el integrante debía salir del grupo");

  step("admin: una edición rechazada en la misma ficha conserva lo escrito y muestra el error ahí");
  await clearNotices();
  await field("name").fill("Mismo Lugar");
  held = await holdRoute(page, editUrl, "No se pudo guardar");
  await save();
  await held.release();
  await messageIs("No se pudo guardar");
  assert((await field("name").inputValue()) === "Mismo Lugar", "debía conservarse lo escrito");
  assert((await toasts()).length === 0, `no debía haber avisos, vi ${JSON.stringify(await toasts())}`);

  step("admin: si está en otra vista cuando se rechaza, además avisa");
  held = await holdRoute(page, editUrl, "Tampoco se pudo guardar");
  await save();
  await held.arrived;
  await page.click('.tab[data-view="courses"]:visible');
  await held.release();
  await oneToast("Tampoco se pudo guardar", "en otra vista");
  await messageIs("Tampoco se pudo guardar");
  assert((await field("name").inputValue()) === "Mismo Lugar", "debía conservarse lo escrito en otra vista");
});
