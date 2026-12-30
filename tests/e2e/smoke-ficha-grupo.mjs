import { ADMIN, STUDENT, addStudentToSecondGroup, apiPost, assert, cancelDemoSubmission, holdRoute, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";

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
  const messages = async () => (await page.locator("#group-workspace .detail-actions .submission-meta, #group-workspace [data-member-status]").allTextContents()).join("");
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

  step("docente que no administra el curso: ve el resultado de quitar a un integrante");
  const helper = { email: "ayudante@quantify.local", password: "clave-segura" };
  const { id: helperId } = await apiPost(page, "/api/users", { ...helper, display_name: "Ayudante", role: "docente" });
  const studentId = await page.evaluate(async (email) => (await (await fetch("/api/academic/context")).json()).students.find((s) => s.email === email).id, STUDENT.email);
  await apiPost(page, "/api/academic/institutes/instituto/staff", { user_id: helperId, manager: false });
  await apiPost(page, `/api/academic/courses/${COURSE}/staff`, { user_id: helperId, manager: false });
  await apiPost(page, `/api/academic/groups/${first}/members`, { user_id: studentId });
  const { page: helperPage, context: helperContext } = await login(helper, "ayudante");
  await helperPage.click('.tab[data-view="groups"]:visible');
  await helperPage.click(`#group-directory [data-group-open][data-group-id="${first}"]`);
  assert(!(await helperPage.locator("#group-profile-form").isVisible()), "el ayudante no debía ver los datos del grupo");
  held = await holdRoute(helperPage, removeUrl, "No se pudo quitar");
  await helperPage.click("#group-members [data-remove-group-member]");
  await held.release();
  await helperPage.locator('#group-members :text-is("No se pudo quitar")').waitFor({ timeout: 10_000 });
  await helperPage.click("#group-members [data-remove-group-member]");
  await helperPage.locator('#group-members :text-is("Estudiante removido del grupo")').waitFor({ timeout: 10_000 });
  assert((await helperPage.locator(".toast").count()) === 0, "con la ficha a la vista no debía haber avisos");
  await helperContext.close();

  const reopen = async () => {
    await page.reload();
    await page.waitForLoadState("networkidle");
    await page.click('.tab[data-view="groups"]:visible');
  };
  const weekday = () => field("weekday").inputValue();
  const valueIs = async (locator, expected, when) => {
    const seen = await locator.inputValue();
    assert(seen === expected, `${when}: debía verse "${expected}", vi "${seen}"`);
  };
  const namesMessageIs = (text) =>
    page.waitForFunction((t) => document.querySelector("#group-subgroup-names-form .submission-meta")?.textContent === t, text, { timeout: 10_000 });

  step("admin: quitar a un integrante conserva lo escrito en los dos formularios");
  await apiPost(page, `/api/academic/groups/${first}/members`, { user_id: studentId });
  await reopen();
  await open(first);
  await field("name").fill("Sin Guardar");
  await subgroup(2).fill("Dos sin guardar");
  await page.click("#group-members [data-remove-group-member]");
  await refreshed("Estudiante removido del grupo");
  await valueIs(field("name"), "Sin Guardar", "al quitar");
  await valueIs(subgroup(2), "Dos sin guardar", "al quitar");
  await valueIs(subgroup(1), "Primero", "al quitar");
  await valueIs(field("id"), first, "al quitar");
  await back();

  step("admin: una respuesta anterior a un guardado no trae de vuelta los datos viejos");
  const load = () => page.evaluate(async () => (await import("/academic.js")).loadAcademic());
  const oldContext = async () => {
    const asked = Promise.withResolvers();
    const gate = Promise.withResolvers();
    await page.route("**/api/academic/context", async (route) => {
      const response = await route.fetch();
      asked.resolve();
      await gate.promise;
      await route.fulfill({ response });
    }, { times: 1 });
    const loading = load().then(() => null, (error) => error.message);
    await asked.promise;
    return async () => {
      gate.resolve();
      const answer = await Promise.race([loading, page.waitForTimeout(10_000).then(() => "no terminó")]);
      assert(answer === null, `quien esperaba la respuesta descartada no debía ver un error, vi "${answer}"`);
    };
  };
  await open(first);
  let arrives = await oldContext();
  await subgroup(3).fill("Reciente");
  await saveNames();
  await namesMessageIs("Nombres guardados");
  await arrives();
  await valueIs(subgroup(3), "Reciente", "al llegar la respuesta anterior a los nombres");
  arrives = await oldContext();
  await page.click("#group-board [data-board-discard]", { timeout: 1_000 }).catch(() => {});
  await page.selectOption("#group-board [data-board-add-select]", studentId);
  await page.click("#group-board [data-board-add]");
  await page.waitForSelector("#group-members [data-remove-group-member]");
  await arrives();
  assert((await page.locator("#group-members [data-remove-group-member]").count()) === 1, "el integrante agregado debía seguir en el grupo");
  arrives = await oldContext();
  await page.check(`#group-board [data-board-select="${studentId}"]`);
  await page.click('#group-board [data-board-target="3"]');
  await page.click("#group-board [data-board-save]");
  const inThird = `#group-board [data-board-column="3"] [data-board-user="${studentId}"]`;
  await page.waitForSelector(`#group-board:has-text("Cambios guardados") ${inThird.replace("#group-board ", "")}`);
  await arrives();
  assert((await page.locator(inThird).count()) === 1, "el subgrupo guardado en el tablero debía seguir");
  arrives = await oldContext();
  await field("name").fill("Nombre Nuevo");
  await save();
  await page.waitForFunction(() => document.querySelector("#group-workspace h3").textContent === "Nombre Nuevo", null, { timeout: 10_000 });
  await arrives();
  assert((await page.locator("#group-workspace h3").first().textContent()) === "Nombre Nuevo", "la respuesta más vieja no debía reemplazar a la nueva");
  await clearNotices();
  await page.click("#group-members [data-remove-group-member]");
  await refreshed("Estudiante removido del grupo");
  await subgroup(3).fill("");
  await saveNames();
  await namesMessageIs("Nombres guardados");
  await back();

  step("admin: agregar en un grupo no borra el mensaje de otro y, si se rechaza, avisa");
  const memberUrl = `**/api/academic/groups/${first}/members`;
  const addMember = async (error = null) => {
    held = await holdRoute(page, memberUrl, error);
    await page.selectOption("#group-board [data-board-add-select]", studentId);
    await page.click("#group-board [data-board-add]");
    await held.arrived;
  };
  const countIs = (id, count) =>
    page.waitForFunction(
      ([group, expected]) => document.querySelector(`#group-directory tr:has([data-group-open][data-group-id="${group}"]) td:nth-child(3) strong`)?.textContent === expected,
      [id, String(count)],
      { timeout: 10_000 },
    );
  for (const error of ["No se pudo agregar", null]) {
    const when = `agregar ${error ? "rechazado" : "aceptado"}`;
    await clearNotices();
    await open(first);
    const name = await page.locator("#group-workspace h3").first().textContent();
    await addMember(error);
    await back();
    await open(other);
    await page.click(`#group-members [data-remove-group-member][data-student-id="${studentId}"]`);
    await refreshed("Estudiante removido del grupo");
    await held.release();
    await countIs(first, error ? 0 : 1);
    await page.waitForTimeout(300);
    assert((await messages()) === "Estudiante removido del grupo", `${when}: el mensaje del grupo abierto debía seguir, vi "${await messages()}"`);
    const expected = error ? `No se pudo terminar de agregar estudiantes a ${name}: ${error}` : "";
    assert((await toasts()).join("|") === expected, `${when}: avisos inesperados: ${JSON.stringify(await toasts())}`);
    await apiPost(page, `/api/academic/groups/${other}/members`, { user_id: studentId });
    await load();
    await back();
  }
  await apiPost(page, `/api/academic/groups/${first}/members/remove`, { user_id: studentId });
  await load();

  step("admin: el estudiante agregado se ve aunque los cursos se actualicen mientras se agrega");
  await open(first);
  await addMember();
  await load();
  await held.release();
  await page.waitForSelector('#group-board:has-text("Estudiante agregado al grupo")');
  assert((await page.locator("#group-members [data-remove-group-member]").count()) === 1, "el estudiante agregado debía verse en el grupo");
  await apiPost(page, `/api/academic/groups/${first}/members/remove`, { user_id: studentId });
  await load();
  await back();

  step("admin: el final de un guardado de otro grupo conserva lo escrito");
  await clearNotices();
  await open(first);
  await field("name").fill("Grupo Tres");
  held = await holdRoute(page, editUrl);
  await save();
  await held.arrived;
  await back();
  await open(other);
  await field("name").fill("Otro Sin Guardar");
  await subgroup(3).fill("Tres sin guardar");
  await held.release();
  await refreshed("Grupo actualizado");
  await valueIs(field("name"), "Otro Sin Guardar", "al terminar el otro guardado");
  await valueIs(subgroup(3), "Tres sin guardar", "al terminar el otro guardado");
  await valueIs(field("id"), other, "al terminar el otro guardado");

  step("admin: volver a abrir el mismo grupo muestra lo guardado");
  const dirty = async () => {
    await field("name").fill("Descartado");
    await subgroup(3).fill("Descartado");
  };
  const clean = async (when) => {
    await valueIs(field("name"), "Otro Grupo", when);
    await valueIs(subgroup(3), "", when);
  };
  await dirty();
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(`#course-catalog [data-course-open][data-course-id="${COURSE}"]`);
  await page.locator(`#course-workspace [data-group-open][data-group-id="${other}"]`).first().evaluate((button) => button.click());
  await page.waitForSelector("#groups-view.active");
  await clean("desde Cursos");
  await dirty();
  await back();
  await open(other);
  await clean("desde el listado");
  await dirty();
  await page.click('.tab[data-view="groups"]:visible');
  await open(other);
  await clean("desde la pestaña");
  await back();

  step("admin: un rechazo conserva lo último que se escribió");
  await open(first);
  await field("name").fill("Enviado");
  held = await holdRoute(page, editUrl, "No se pudo guardar");
  await save();
  await held.arrived;
  await field("name").fill("Escrito después");
  await held.release();
  await messageIs("No se pudo guardar");
  await valueIs(field("name"), "Escrito después", "edición rechazada");
  await subgroup(1).fill("Nombre enviado");
  held = await holdRoute(page, `**/api/academic/groups/${first}/subgroups/1/name`, "No se pudo nombrar");
  await saveNames();
  await held.arrived;
  await subgroup(1).fill("Nombre posterior");
  await held.release();
  await namesMessageIs("No se pudo nombrar");
  await valueIs(subgroup(1), "Nombre posterior", "nombre rechazado");
  await valueIs(field("name"), "Escrito después", "nombre rechazado");
  await back();

  step("admin: al guardar, lo que cambió mientras tanto queda y el resto muestra lo guardado");
  await open(first);
  await field("name").fill("Grupo Cuatro");
  held = await holdRoute(page, editUrl);
  await save();
  await held.arrived;
  await field("weekday").selectOption("3");
  await held.release();
  await messageIs("Cambios guardados");
  await page.waitForFunction(() => document.querySelector("#group-workspace h3").textContent === "Grupo Cuatro", null, { timeout: 10_000 });
  await valueIs(field("name"), "Grupo Cuatro", "edición aceptada");
  assert((await weekday()) === "3", `el día elegido mientras se guardaba debía quedar, vi "${await weekday()}"`);
  await subgroup(1).fill("  Con espacios  ");
  await subgroup(2).fill("Dos enviado");
  held = await holdRoute(page, `**/api/academic/groups/${first}/subgroups/2/name`);
  await saveNames();
  await held.arrived;
  await subgroup(2).fill("Dos posterior");
  await held.release();
  await namesMessageIs("Nombres guardados");
  await valueIs(subgroup(1), "Con espacios", "nombres aceptados");
  await valueIs(subgroup(2), "Dos posterior", "nombres aceptados");
  assert((await weekday()) === "3", "guardar los nombres no debía borrar el día elegido");
  await saveNames();
  await page.waitForFunction(() => document.querySelector('#group-subgroup-names-form input[name="2"]').defaultValue === "Dos posterior", null, { timeout: 10_000 });
  const posts = [];
  page.on("request", (request) => request.url().includes("/subgroups/") && posts.push(request.url()));
  await saveNames();
  await namesMessageIs("Sin cambios");
  assert(posts.length === 0, `sin cambios no debía guardarse nada, vi ${JSON.stringify(posts)}`);

  step("admin: los movimientos del tablero y la fecha escrita siguen después de redibujar");
  await apiPost(page, `/api/academic/groups/${first}/members`, { user_id: studentId });
  await reopen();
  await open(first);
  await page.check(`#group-board [data-board-select="${studentId}"]`);
  await page.click('#group-board [data-board-target="2"]');
  await page.click("#group-dates summary");
  const date = page.locator('#group-dates [data-date-field="session_date"]').first();
  await date.fill("2027-03-10");
  await field("name").fill("Grupo Cinco");
  await save();
  await messageIs("Cambios guardados");
  await page.waitForLoadState("networkidle");
  await valueIs(date, "2027-03-10", "la fecha");
  assert(await page.locator(`#group-board [data-board-column="2"] [data-board-user="${studentId}"]`).count(), "el movimiento sin guardar debía seguir en el tablero");
  await page.click("#group-board [data-board-discard]");

  step("admin: la fecha que se está escribiendo sigue después de redibujar y se guarda recién al salir");
  const datePosts = [];
  page.on("request", (request) => request.method() === "POST" && request.url().endsWith("/dates") && datePosts.push(request.postDataJSON()));
  const due = page.locator('#group-dates [data-date-field="due_date"]').first();
  const isFocused = (locator) => locator.evaluate((el) => el === document.activeElement);
  const datesRedrawn = async (action) => {
    await page.evaluate(() => (document.querySelector("#group-dates tbody").dataset.before = "1"));
    await action();
    await page.waitForFunction(() => document.querySelector("#group-dates tbody:not([data-before])"), null, { timeout: 10_000 });
  };
  const leaveDate = async (locator, how) => {
    datePosts.length = 0;
    await datesRedrawn(() => (how === "Enter" ? locator.press("Enter") : locator.blur()));
  };
  const datesKept = async (action) => {
    const answered = page.waitForResponse((response) => response.url().endsWith("/practice-dates"));
    await action();
    await (await answered).finished();
    await page.waitForTimeout(300);
  };
  const typeWhileSaving = async (type) => {
    held = await holdRoute(page, editUrl);
    await save();
    await held.arrived;
    await type();
    datePosts.length = 0;
  };
  for (const [typedDate, how] of [["2027-04-14", "blur"], ["2027-04-21", "Enter"]]) {
    await typeWhileSaving(() => date.fill(typedDate));
    await datesKept(() => held.release());
    assert(datePosts.length === 0, `redibujar no debía guardar la fecha, vi ${JSON.stringify(datePosts)}`);
    await valueIs(date, typedDate, "la fecha a medio escribir");
    assert(await isFocused(date), "la fecha debía conservar el foco");
    await leaveDate(date, how);
    assert(datePosts.length === 1 && datePosts[0].session_date === typedDate, `la fecha debía guardarse una vez (${how}), vi ${JSON.stringify(datePosts)}`);
    await valueIs(date, typedDate, "la fecha guardada");
  }

  step("admin: una fecha incompleta también sigue escrita");
  const incomplete = () => due.evaluate((el) => el.validity.badInput);
  await clearNotices();
  await typeWhileSaving(async () => {
    await due.evaluate((el) => (el.value = ""));
    await due.focus();
    await page.keyboard.type("10");
    assert(await incomplete(), "la fecha debía estar incompleta");
  });
  const reloaded = page.waitForResponse((response) => response.url().endsWith("/practice-dates"));
  await held.release();
  await refreshed("Grupo actualizado");
  await (await reloaded).finished();
  await page.waitForTimeout(300);
  assert(await incomplete(), "la fecha incompleta debía seguir escrita");
  assert(await isFocused(due), "la fecha incompleta debía conservar el foco");
  assert(datePosts.length === 0, `la fecha incompleta no debía guardarse, vi ${JSON.stringify(datePosts)}`);
  await due.fill("2027-05-05");
  await leaveDate(due, "Enter");

  step("admin: actualizar la tabla a mitad de una fecha guardada no cambia lo que se escribe");
  for (const [base, before, after] of [
    ["2027-05-05", ["1"], ["2"]],
    ["2028-01-01", ["1"], ["2"]],
    ["2027-05-05", ["ArrowRight"], ["1", "2"]],
  ]) {
    const press = async (keys) => {
      for (const key of keys) await page.keyboard.press(key);
    };
    await due.fill("2027-06-06");
    await leaveDate(due, "Enter");
    await due.fill(base);
    await leaveDate(due, "Enter");
    await due.blur();
    await due.focus();
    await valueIs(due, base, "antes de escribir");
    await press([...before, ...after]);
    const expected = await due.inputValue();
    assert(expected !== base, "escribir debía cambiar la fecha");
    await due.evaluate((el) => (el.value = el.defaultValue));
    await due.blur();
    await typeWhileSaving(async () => {
      await due.focus();
      await press(before);
    });
    await datesKept(() => held.release());
    await press(after);
    await valueIs(due, expected, `${base}, al actualizarse después de ${before}`);
    await leaveDate(due, "blur");
    assert(datePosts.length === 1 && datePosts[0].due_date === expected, `debía guardarse una vez la fecha escrita, vi ${JSON.stringify(datePosts)}`);
    await valueIs(due, expected, "la fecha guardada");
  }

  step("admin: una respuesta pedida antes de guardar una fecha no trae de vuelta la anterior");
  const early = Promise.withResolvers();
  const asked = Promise.withResolvers();
  await page.route("**/practice-dates", async (route) => {
    const response = await route.fetch();
    asked.resolve();
    await early.promise;
    await route.fulfill({ response });
  }, { times: 1 });
  await load();
  await asked.promise;
  held = await holdRoute(page, "**/practices/*/dates");
  await due.fill("2027-07-07");
  await due.press("Enter");
  await held.arrived;
  await datesKept(() => early.resolve());
  await valueIs(due, "2027-07-07", "mientras se guarda");
  await datesRedrawn(() => held.release());
  await valueIs(due, "2027-07-07", "al terminar de guardar");

  step("admin: un pedido viejo de las fechas que falla o llega tarde no reemplaza la tabla nueva");
  const practiceId = await due.evaluate((el) => el.closest("tr").dataset.practiceId);
  const saveInField = async (value) => {
    await due.fill(value);
    await due.press("Enter");
  };
  const saveElsewhere = async (value) => {
    await apiPost(page, `/api/academic/groups/${first}/practices/${practiceId}/dates`, { due_date: value });
    await load();
  };
  for (const [when, change, value, fails] of [
    ["falla después de guardar", saveInField, "2027-07-14", true],
    ["falla después de otro pedido", saveElsewhere, "2027-07-21", true],
    ["llega después de otro pedido", saveElsewhere, "2027-07-28", false],
  ]) {
    const older = Promise.withResolvers();
    const arrived = Promise.withResolvers();
    await page.route("**/practice-dates", async (route) => {
      const response = await route.fetch();
      arrived.resolve();
      await older.promise;
      await route.fulfill(fails ? { status: 500, json: { error: "Pedido viejo" } } : { response });
    }, { times: 1 });
    await load();
    await arrived.promise;
    await datesRedrawn(() => change(value));
    await datesKept(() => older.resolve());
    const seen = await page.locator("#group-dates [data-group-dates]").evaluate((box) => box.querySelector('[data-date-field="due_date"]')?.value ?? box.textContent);
    assert(seen === value, `${when}: debía seguir la fecha ${value}, vi "${seen}"`);
    await datesRedrawn(load);
  }

  step("admin: actualizar la tabla no guarda la fecha que se está escribiendo");
  held = await holdRoute(page, "**/practices/*/dates");
  await date.fill("2027-04-28");
  await due.focus();
  await held.arrived;
  await due.fill("2027-05-12");
  datePosts.length = 0;
  await datesKept(() => held.release());
  await valueIs(due, "2027-05-12", "al actualizar la tabla");
  assert(await isFocused(due), "la fecha debía conservar el foco al actualizar la tabla");
  assert(datePosts.length === 0, `actualizar la tabla no debía guardar la fecha, vi ${JSON.stringify(datePosts)}`);
  await leaveDate(due, "blur");

  step("admin: «Restablecer» muestra su resultado aunque la fila tenga una fecha incompleta");
  const typeDay = async (locator, digits = "10") => {
    await locator.evaluate((el) => (el.value = ""));
    await locator.focus();
    await page.keyboard.type(digits);
    assert(await locator.evaluate((el) => el.validity.badInput), "el campo debía estar incompleto");
  };
  const row = page.locator("#group-dates tbody tr").first();
  assert((await row.locator(".chip").count()) > 0, "la fila debía tener fechas cambiadas");
  await typeDay(due);
  await datesRedrawn(() => row.locator("[data-reset-dates]").click());
  assert((await row.locator(".chip, [data-reset-dates]").count()) === 0, "al restablecer no debía quedar la marca ni el botón");
  assert((await date.inputValue()) !== "2027-04-28" && (await due.inputValue()) !== "2027-05-12", "debían verse las fechas del curso");

  step("admin: un rechazo en otra fecha vuelve a lo guardado aunque quede una incompleta");
  const original = await date.inputValue();
  await typeDay(due);
  held = await holdRoute(page, "**/practices/*/dates", "Fecha rechazada");
  await date.fill("2027-04-29");
  await datesRedrawn(async () => {
    await date.press("Enter");
    await held.release();
  });
  await valueIs(date, original, "fecha rechazada");

  step("admin: al completar la fecha y salir no vuelve la anterior mientras se guarda");
  const datesAsked = [];
  page.on("request", (request) => request.url().endsWith("/practice-dates") && datesAsked.push(request.url()));
  await typeWhileSaving(() => typeDay(due));
  const postponed = page.waitForResponse((response) => response.url().endsWith("/practice-dates"));
  await held.release();
  await (await postponed).finished();
  await page.waitForTimeout(300);
  assert(await incomplete(), "la fecha incompleta debía seguir escrita");
  datesAsked.length = 0;
  held = await holdRoute(page, "**/practices/*/dates");
  await due.fill("2027-05-26");
  await due.blur();
  await held.arrived;
  await page.waitForTimeout(300);
  assert(datesAsked.length === 0, "las fechas no debían pedirse antes de terminar de guardar");
  await valueIs(due, "2027-05-26", "mientras se guarda");
  await datesRedrawn(() => held.release());
  await valueIs(due, "2027-05-26", "al terminar de guardar");

  step("admin: una hora incompleta no borra la guardada");
  const start = field("start_time");
  const storedStart = () =>
    page.evaluate(async (id) => (await (await fetch("/api/academic/context")).json()).courses.flatMap((c) => c.groups).find((g) => g.id === id).start_time, first);
  await clearNotices();
  await start.fill("08:00");
  await field("end_time").fill("10:00");
  await save();
  await refreshed("Grupo actualizado");
  const typeHour = async () => {
    await start.focus();
    await page.keyboard.press("Backspace");
    assert(await start.evaluate((el) => el.validity.badInput), "la hora debía estar incompleta");
  };
  await typeHour();
  await saveNames();
  await namesMessageIs("Sin cambios");
  await valueIs(start, "08:00", "al redibujar");
  for (const error of ["No se pudo guardar", null]) {
    await clearNotices();
    held = await holdRoute(page, editUrl, error);
    await save();
    await held.arrived;
    await typeHour();
    await held.release();
    if (error) await messageIs(error);
    else await refreshed("Grupo actualizado");
    await valueIs(start, "08:00", error ? "al rechazarse" : "al guardarse");
  }
  await clearNotices();
  await save();
  await refreshed("Grupo actualizado");
  assert((await storedStart()) === "08:00", `la hora guardada debía seguir, vi "${await storedStart()}"`);

  step("admin: el aviso de quitar a un integrante se va al volver a agregarlo");
  await page.click("#group-members [data-remove-group-member]");
  await page.waitForSelector('#group-members [data-member-status]:has-text("Estudiante removido del grupo")');
  await page.selectOption("#group-board [data-board-add-select]", studentId);
  await page.click("#group-board [data-board-add]");
  await page.waitForSelector("#group-members [data-remove-group-member]");
  assert((await page.locator("#group-members [data-member-status]").count()) === 0, "el aviso de quitar no debía seguir");
  await due.fill("2027-05-12");
  await leaveDate(due, "Enter");

  step("admin: si no se pueden recargar las fechas, avisa y conserva la que se está escribiendo");
  await page.waitForSelector(".toast");
  await clearNotices();
  await typeWhileSaving(() => due.fill("2027-05-19"));
  (await holdRoute(page, "**/practice-dates", "No se pudieron cargar las fechas")).open();
  await held.release();
  await oneToast("No se pudieron cargar las fechas", "sin poder recargar las fechas");
  await valueIs(due, "2027-05-19", "sin poder recargar las fechas");
  await leaveDate(due, "blur");

  step("admin: la fecha escrita no pasa a otro grupo");
  await back();
  await open(other);
  if (!(await page.locator("#group-dates details").evaluate((el) => el.open))) await page.click("#group-dates summary");
  await date.waitFor();
  assert((await date.inputValue()) !== "2027-04-28" && (await due.inputValue()) !== "2027-05-19", "las fechas del primer grupo no debían verse en el otro");
  await back();

  step("admin: si un nombre se guarda y el siguiente se rechaza, las entregas muestran el guardado");
  const { page: studentPage, context: studentContext } = await login(STUDENT, "estudiante");
  await cancelDemoSubmission(studentPage, "p1-estadistica");
  await apiPost(studentPage, `/api/academic/groups/${other}/practice-subgroup`, { practice_id: "p1-estadistica", subgroup_number: 1 });
  const definition = await studentPage.evaluate(async () => (await fetch("/api/practices/p1-estadistica/definition")).json());
  const count = definition.determinations?.count ?? definition.parts?.find((part) => part.determinations)?.determinations.count;
  await apiPost(studentPage, "/api/submissions/form", {
    course_id: COURSE,
    group_id: other,
    practice_id: "p1-estadistica",
    subgroup_number: 1,
    measurements: definition.quantities.map((q) => {
      const base = q.default_value ?? 1.234;
      const series = q.is_given ? [base] : [base * 0.97, base, base * 1.04, base * 1.01];
      return {
        quantity_id: q.id,
        instrument_id: null,
        scale_id: null,
        values: q.per_determination ? [] : series,
        operator_replicas: q.per_determination ? Array.from({ length: count }, () => series) : null,
        given_u: q.is_given && q.has_uncertainty ? base / 100 : null,
      };
    }),
  });
  await studentContext.close();
  await reopen();
  await open(other);
  await subgroup(1).fill("Los Primeros");
  await subgroup(2).fill("Los Segundos");
  held = await holdRoute(page, `**/api/academic/groups/${other}/subgroups/2/name`, "No se pudo nombrar");
  await saveNames();
  await held.release();
  await namesMessageIs("No se pudo nombrar");
  await page.waitForFunction(() => document.querySelector("#submission-list").textContent.includes("Los Primeros"), null, { timeout: 10_000 });
  await back();

  step("admin: si se guarda pero no se pueden recargar los datos, lo dice y conserva lo escrito");
  const reloadFailed = "Se guardó, pero no se pudieron actualizar los datos. Recargá la página.";
  const noReload = (url) => holdRoute(page, url, "No se pudo recargar");
  await clearNotices();
  await open(first);
  await field("name").fill("Grupo Seis");
  await subgroup(4).fill("Cuatro sin guardar");
  (await noReload("**/api/academic/context")).open();
  await save();
  await messageIs(reloadFailed);
  await valueIs(field("name"), "Grupo Seis", "sin poder recargar");
  await valueIs(subgroup(4), "Cuatro sin guardar", "sin poder recargar");
  assert((await toasts()).length === 0, `no debía haber avisos, vi ${JSON.stringify(await toasts())}`);
  assert((await storedName(first)) === "Grupo Seis", "el grupo debía quedar guardado");
  (await noReload("**/api/submissions")).open();
  await saveNames();
  await namesMessageIs(reloadFailed);
  await valueIs(subgroup(4), "Cuatro sin guardar", "sin poder recargar las entregas");
  await valueIs(field("name"), "Grupo Seis", "sin poder recargar las entregas");
  assert((await toasts()).length === 0, `no debía haber avisos, vi ${JSON.stringify(await toasts())}`);
  await field("name").fill("Grupo Siete");
  held = await noReload("**/api/academic/context");
  await save();
  await held.arrived;
  await back();
  await open(other);
  await held.release();
  await oneToast(reloadFailed, "sin poder recargar después de salir");
  await noMessage("sin poder recargar después de salir");

  step("admin: si el curso se archiva mientras se escribe una fecha, los campos quedan bloqueados");
  await back();
  await open(first);
  await page.click("#group-dates summary");
  await date.waitFor();
  const course = await page.evaluate(async (id) => (await (await fetch("/api/academic/context")).json()).courses.find((c) => c.id === id), COURSE);
  const setActive = async (active) => {
    await apiPost(page, `/api/academic/courses/${COURSE}`, { name: course.name, term: course.term, active });
    await page.evaluate(async () => (await import("/academic.js")).loadAcademic());
  };
  const allDisabled = (value) => page.locator("#group-dates [data-date-field]").evaluateAll((inputs, expected) => inputs.every((input) => input.disabled === expected), value);
  const typings = {
    "incompleta": async () => {
      await due.evaluate((el) => (el.value = ""));
      await due.focus();
      await page.keyboard.type("10");
      assert(await incomplete(), "la fecha debía estar incompleta");
    },
    "completa": () => due.fill("2027-06-02"),
  };
  for (const [kind, type] of Object.entries(typings)) {
    for (const error of [null, "No se pudieron cargar las fechas"]) {
      const when = `fecha ${kind}, ${error ? "sin poder recargar" : "recargada"}`;
      await clearNotices();
      await type();
      datePosts.length = 0;
      held = await holdRoute(page, "**/practice-dates", error);
      await setActive(false);
      await held.arrived;
      assert(await allDisabled(true), `${when}: con el curso archivado las fechas debían bloquearse sin esperar la respuesta`);
      await held.release();
      await page.waitForTimeout(300);
      assert(await allDisabled(true), `${when}: las fechas debían seguir bloqueadas después de la respuesta`);
      assert(datePosts.length === 0, `${when}: no debía guardarse nada, vi ${JSON.stringify(datePosts)}`);
      held = await holdRoute(page, "**/practice-dates");
      await setActive(true);
      await held.arrived;
      assert(await allDisabled(false), `${when}: al reactivar el curso las fechas debían habilitarse`);
      await held.release();
      await page.waitForTimeout(300);
      await due.waitFor();
      assert(await allDisabled(false), `${when}: las fechas debían seguir habilitadas después de la respuesta`);
    }
  }

  step("admin: una respuesta pedida antes de archivar no vuelve a habilitar las fechas");
  held = await holdRoute(page, "**/practices/*/dates");
  await due.fill("2027-06-09");
  await due.press("Enter");
  await held.arrived;
  await setActive(false);
  await datesRedrawn(() => held.release());
  assert(await allDisabled(true), "las fechas debían seguir bloqueadas");
});
