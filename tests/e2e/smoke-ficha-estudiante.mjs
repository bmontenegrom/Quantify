import { ADMIN, STUDENT, addStudentToSecondGroup, apiPost, assert, holdRoute, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";

await withE2E({ port: process.env.E2E_PORT ?? "8239", dbName: "quantify-ficha-estudiante.db" }, async ({ login }) => {
  await addStudentToSecondGroup(login);
  const { page } = await login(ADMIN, "admin");
  await page.waitForLoadState("networkidle");
  const other = await apiPost(page, "/api/users", { display_name: "Otra Persona", email: "otra@quantify.local", password: "otra-clave-123", role: "estudiante" });
  await page.reload();
  await page.waitForLoadState("networkidle");

  const field = (name) => page.locator(`#student-profile-form [name="${name}"]`);
  const shown = async () => Object.fromEntries(await Promise.all(["display_name", "email", "document", "role"].map(async (name) => [name, await field(name).inputValue()])));
  const expectForm = async (expected, when) => {
    const seen = await shown();
    for (const [name, value] of Object.entries(expected)) assert(seen[name] === value, `${when}: ${name} debía ser "${value}", vi ${JSON.stringify(seen)}`);
  };
  const statusIs = (text) =>
    page.waitForFunction((t) => document.querySelector("#student-profile-form .submission-meta")?.textContent.includes(t), text);
  const save = () => page.click('#student-profile-form button[type="submit"]');
  const openStudent = (id) => page.click(`#student-directory [data-student-open][data-student-id="${id}"]`);
  const back = () => page.click("#student-workspace-back");
  const points = () => page.locator("#student-workspace [data-student-points]").textContent();
  const pointsAre = (text) => page.waitForFunction((t) => document.querySelector("#student-workspace [data-student-points]")?.textContent === t, text);
  const focused = (locator) => locator.evaluate((el) => el === document.activeElement);

  const student = await page.evaluate(async (email) => {
    const academic = await (await fetch("/api/academic/context")).json();
    return academic.students.find((s) => s.email === email);
  }, STUDENT.email);

  step("admin: la cédula que escribe sigue ahí, con el foco, cuando llegan las notas");
  let grades = await holdRoute(page, "**/api/grades");
  await page.click('.tab[data-view="students"]:visible');
  await openStudent(student.id);
  await grades.arrived;
  assert((await points()) === "-", `sin notas no debía haber puntos, vi ${await points()}`);
  await field("document").click();
  await page.keyboard.type("6.789.012-3");
  await grades.release();
  await pointsAre("0 / 0");
  await expectForm({ document: "6.789.012-3", display_name: student.display_name }, "al llegar las notas");
  assert(await focused(field("document")), "la cédula debía conservar el foco");
  assert((await page.locator("#student-grades-panel").textContent()).includes("no tiene ítems evaluables"), "el panel de notas debía actualizarse");

  step("admin: si el servidor rechaza el guardado, queda todo lo escrito");
  const typed = { display_name: "Nombre Nuevo", email: "docente@quantify.local", document: "6.789.012-3", role: "docente" };
  await field("display_name").fill(typed.display_name);
  await field("email").fill(typed.email);
  await field("role").selectOption(typed.role);
  const rejected = page.waitForResponse((r) => r.url().includes("/api/users/"));
  await save();
  assert(!(await rejected).ok(), "el email repetido debía rechazarse");
  await page.waitForFunction(() => document.querySelector("#student-profile-form .submission-meta")?.textContent.trim());
  await expectForm(typed, "después del rechazo");
  assert((await page.locator(".toast").count()) === 0, "con la ficha a la vista, el error solo debía verse en la ficha");
  await field("email").fill(STUDENT.email);
  await field("role").selectOption("estudiante");
  await save();
  await statusIs("Cambios guardados");
  await expectForm({ display_name: "Nombre Nuevo", email: STUDENT.email, document: "67890123", role: "estudiante" }, "después de guardar");

  step("admin: quitar y asignar un grupo no borra el nombre sin guardar");
  const groups = page.locator("#student-groups-panel [data-remove-group-member]");
  const before = await groups.count();
  assert(before > 0, "el estudiante debía tener un grupo para quitar");
  const removed = await groups.first().getAttribute("data-group-id");
  const groupsAre = (count) => page.waitForFunction((n) => document.querySelectorAll("#student-groups-panel [data-remove-group-member]").length === n, count);
  await field("display_name").fill("Nombre Sin Guardar");
  await groups.first().click();
  await groupsAre(before - 1);
  await expectForm({ display_name: "Nombre Sin Guardar", document: "67890123" }, "al quitar el grupo");
  await page.selectOption('#student-group-form select[name="group_id"]', removed);
  await page.click('#student-group-form button[type="submit"]');
  await groupsAre(before);
  await expectForm({ display_name: "Nombre Sin Guardar", document: "67890123" }, "al asignar el grupo");

  step("admin: lo que cambia mientras se guarda queda, y lo demás muestra lo guardado");
  const saveHeldAndType = async (name) => {
    const held = await holdRoute(page, `**/api/users/${student.id}`);
    await save();
    await held.arrived;
    await field("display_name").fill(name);
    await held.release();
    await statusIs("Cambios guardados");
  };
  await page.evaluate(() => (document.querySelector("#student-profile-form .submission-meta").textContent = ""));
  await field("document").fill("1.111.111-1");
  await saveHeldAndType("Nombre Posterior");
  await expectForm({ display_name: "Nombre Posterior", document: "11111111" }, "al terminar de guardar");
  assert((await page.locator("#student-workspace h3").first().textContent()) === "Nombre Sin Guardar", "el título debía mostrar el nombre guardado");

  step("admin: volver a escribir el nombre anterior mientras se guarda también queda");
  await page.evaluate(() => (document.querySelector("#student-profile-form .submission-meta").textContent = ""));
  await saveHeldAndType("Nombre Sin Guardar");
  await expectForm({ display_name: "Nombre Sin Guardar" }, "al volver al nombre anterior");
  assert((await page.locator("#student-workspace h3").first().textContent()) === "Nombre Posterior", "el título debía mostrar el último nombre guardado");

  step("admin: si se guarda pero no se pueden recargar los datos, queda lo escrito");
  await field("display_name").fill("Nombre Final");
  const noContext = (route) => route.fulfill({ status: 500, contentType: "application/json", body: '{"error":"No se pudo recargar"}' });
  await page.route("**/api/academic/context", noContext);
  await save();
  await statusIs("Se guardó, pero no se pudieron actualizar los datos. Recargá la página.");
  await expectForm({ display_name: "Nombre Final" }, "sin poder recargar");
  await page.unroute("**/api/academic/context", noContext);
  await save();
  await statusIs("Cambios guardados");

  step("admin: volver al listado, la pestaña y abrir a otra persona descartan lo no guardado");
  const saved = { display_name: "Nombre Final", document: "11111111" };
  await field("display_name").fill("Descartado");
  await back();
  await openStudent(student.id);
  await expectForm(saved, "al volver a abrir desde el listado");
  await field("display_name").fill("Descartado");
  await page.click('.tab[data-view="students"]:visible');
  await openStudent(student.id);
  await expectForm(saved, "al volver a abrir desde la pestaña");
  await field("display_name").fill("Descartado");
  await page.evaluate(async (id) => (await import("/students.js")).openStudentWorkspace(id), other.id);
  await expectForm({ display_name: "Otra Persona", email: "otra@quantify.local" }, "al abrir a otra persona");
  await page.evaluate(async (id) => (await import("/students.js")).openStudentWorkspace(id), student.id);
  await expectForm(saved, "al volver de otra persona");

  step("admin: volver a abrir la ficha desde Grupos descarta lo no guardado");
  await field("display_name").fill("Descartado");
  await field("role").selectOption("admin");
  await page.click('.tab[data-view="groups"]:visible');
  await page.locator(`#group-directory [data-group-open][data-group-id="${removed}"]`).first().click();
  await page.locator(`#group-workspace [data-student-open][data-student-id="${student.id}"]`).first().click();
  await field("role").waitFor();
  await expectForm({ ...saved, role: "estudiante" }, "al volver a abrir desde Grupos");

  step("admin: si sale y vuelve a abrir la ficha mientras se guarda, ve lo guardado");
  const titleIs = (text) => page.waitForFunction((t) => document.querySelector("#student-workspace h3")?.textContent === t, text);
  const formStatus = () => page.locator("#student-profile-form .submission-meta").textContent();
  await field("display_name").fill("Guardado Al Salir");
  await field("document").fill("2.222.222-2");
  let held = await holdRoute(page, `**/api/users/${student.id}`);
  await save();
  await held.arrived;
  await back();
  await openStudent(student.id);
  await expectForm(saved, "al volver a abrir antes de la respuesta");
  await held.release();
  await titleIs("Guardado Al Salir");
  await expectForm({ display_name: "Guardado Al Salir", document: "22222222" }, "al terminar el guardado después de volver a abrir");

  step("admin: si el guardado se rechaza después de salir, avisa sin tocar la ficha abierta");
  const rejectAfterLeaving = async (id, expected, when) => {
    await field("display_name").fill("Rechazado");
    await field("email").fill("docente@quantify.local");
    held = await holdRoute(page, `**/api/users/${student.id}`);
    await save();
    await held.arrived;
    await back();
    await openStudent(id);
    await held.release();
    await page.waitForSelector('.toast[data-kind="error"]');
    await expectForm(expected, when);
    assert((await formStatus()) === "", `${when}: la ficha no debía mostrar el error de la otra, vi "${await formStatus()}"`);
    await page.evaluate(() => document.querySelectorAll(".toast").forEach((toast) => toast.remove()));
  };
  await rejectAfterLeaving(student.id, { display_name: "Guardado Al Salir", email: STUDENT.email }, "al volver a abrir la misma ficha");
  await rejectAfterLeaving(other.id, { display_name: "Otra Persona", email: "otra@quantify.local" }, "al abrir a otra persona");
  await back();
  await openStudent(student.id);

  step("admin: si el guardado se rechaza mientras está en otra vista, avisa y la ficha conserva lo escrito");
  await field("display_name").fill("Rechazado");
  await field("email").fill("docente@quantify.local");
  held = await holdRoute(page, `**/api/users/${student.id}`);
  await save();
  await held.arrived;
  await page.click('.tab[data-view="groups"]:visible');
  await held.release();
  await statusIs("ya existe un usuario con ese email");
  assert((await page.locator('.toast[data-kind="error"]:has-text("ya existe un usuario con ese email")').count()) === 1, "en otra vista, el error debía avisarse una vez");
  await expectForm({ display_name: "Rechazado", email: "docente@quantify.local" }, "después del rechazo en otra vista");
  await page.click('.tab[data-view="students"]:visible');
  await openStudent(student.id);

  step("admin: la nota que escribe sigue ahí cuando llegan las notas y se guarda una sola vez");
  await page.waitForLoadState("networkidle");
  const category = { course_id: COURSE, name: "Preguntas", kind: "pregunta", equal_items: true, total_points: 20 };
  await apiPost(page, "/api/grades/categories", category);
  const itemIds = await page.evaluate(async (course) => {
    const { postJson } = await import("/api.js");
    const read = async () => (await (await fetch("/api/grades")).json()).find((b) => b.course.id === course).categories.find((c) => c.name === "Preguntas");
    const { id } = await read();
    for (const name of ["Pregunta 1", "Pregunta 2"]) await postJson("/api/grades/components", { category_id: id, name, max_points: 10 });
    return (await read()).items.map((item) => item.id);
  }, COURSE);
  await back();
  await page.click('.tab[data-view="students"]:visible');
  await page.waitForLoadState("networkidle");
  grades = await holdRoute(page, "**/api/grades");
  await openStudent(student.id);
  await grades.arrived;
  const posted = [];
  page.on("request", (r) => r.method() === "POST" && r.url().endsWith("/api/grades/scores") && posted.push(r.postDataJSON()));
  await page.evaluate(
    async ([component_id, student_id]) => (await import("/api.js")).postJson("/api/grades/scores", { component_id, student_id, raw_points: 4 }),
    [itemIds[1], student.id],
  );
  posted.length = 0;
  const first = page.locator(`#student-grades-panel [data-component-id="${itemIds[0]}"]`);
  const second = page.locator(`#student-grades-panel [data-component-id="${itemIds[1]}"]`);
  await first.click();
  await page.keyboard.type("7");
  await grades.release();
  await pointsAre("4 / 20");
  assert((await first.inputValue()) === "7" && (await focused(first)), `la nota debía conservar el valor y el foco, vi "${await first.inputValue()}"`);
  assert((await second.inputValue()) === "4", `la otra nota debía actualizarse, vi "${await second.inputValue()}"`);
  await page.keyboard.press("Tab");
  await pointsAre("11 / 20");
  await page.waitForLoadState("networkidle");
  assert(posted.length === 1 && posted[0].raw_points === 7, `la nota debía guardarse una sola vez, vi ${JSON.stringify(posted)}`);

  step("admin: después de actualizar el panel de notas, sus celdas se guardan una sola vez");
  await back();
  await openStudent(student.id);
  await page.waitForLoadState("networkidle");
  posted.length = 0;
  await first.fill("8");
  await first.blur();
  await pointsAre("12 / 20");
  assert(posted.length === 1, `la nota debía guardarse una sola vez, vi ${JSON.stringify(posted)}`);

  step("admin: la respuesta de una acción no aparece en la ficha de otra persona");
  page.on("dialog", (dialog) => dialog.accept());
  const extra = await apiPost(page, "/api/academic/courses", { name: "Curso Extra", term: "2027" });
  await page.reload();
  await page.waitForLoadState("networkidle");
  await page.click('.tab[data-view="students"]:visible');
  const messages = async () => (await page.locator("#student-workspace .detail-actions .submission-meta").allTextContents()).join("");
  const toasts = () => page.locator(".toast span").allTextContents();
  const clearNotices = () =>
    page.evaluate(() => {
      document.querySelectorAll(".toast").forEach((toast) => toast.remove());
      document.querySelector("#admin-status").textContent = "";
    });
  const refreshed = (text) => page.waitForFunction((t) => document.querySelector("#admin-status").textContent === t, text, { timeout: 10_000 });
  const title = () => page.locator("#student-workspace h3").first().textContent();
  const removeGroup = `#student-groups-panel [data-remove-group-member][data-group-id="${removed}"]`;
  const actions = [
    {
      name: "inscribir",
      url: "**/api/academic/courses/*/members",
      run: async () => {
        await page.selectOption('#student-course-form select[name="course_id"]', extra.id);
        await page.click('#student-course-form button[type="submit"]');
      },
      saved: "Estudiante inscrito",
    },
    {
      name: "dar de baja",
      url: "**/api/academic/courses/*/members/remove",
      run: () => page.click(`#student-groups-panel [data-unenroll][data-course-id="${extra.id}"]`),
      saved: "Estudiante dado de baja del curso",
    },
    {
      name: "quitar del grupo",
      url: "**/api/academic/groups/*/members/remove",
      run: () => page.click(removeGroup),
      saved: "Estudiante removido del grupo",
    },
    {
      name: "asignar grupo",
      url: "**/api/academic/groups/*/members",
      run: async () => {
        await page.selectOption('#student-group-form select[name="group_id"]', removed);
        await page.click('#student-group-form button[type="submit"]');
      },
      saved: "Estudiante asignado a grupo",
    },
  ];
  for (const { name, url, run, saved: message } of actions) {
    for (const error of [`No se pudo ${name}`, null]) {
      const when = `${name}, ${error ? "rechazado" : "aceptado"}`;
      await openStudent(student.id);
      await clearNotices();
      held = await holdRoute(page, url, error);
      await run();
      await held.arrived;
      await back();
      await openStudent(other.id);
      await held.release();
      if (error) await page.waitForSelector(".toast", { timeout: 10_000 });
      else await refreshed(message);
      assert((await title()) === "Otra Persona", `${when}: debía seguir abierta la otra ficha`);
      assert((await messages()) === "", `${when}: la otra ficha no debía mostrar mensajes, vi "${await messages()}"`);
      assert((await toasts()).join("|") === (error ?? ""), `${when}: avisos inesperados: ${JSON.stringify(await toasts())}`);
      await back();
    }
  }

  step("admin: una acción rechazada mientras está en otra vista avisa una vez");
  await openStudent(student.id);
  await clearNotices();
  held = await holdRoute(page, actions[2].url, "No se pudo quitar");
  await actions[2].run();
  await held.arrived;
  await page.click('.tab[data-view="courses"]:visible');
  await held.release();
  await page.waitForSelector(".toast", { timeout: 10_000 });
  assert((await toasts()).join("|") === "No se pudo quitar", `debía haber un solo aviso, vi ${JSON.stringify(await toasts())}`);

  step("admin: en la misma ficha el resultado se ve en la ficha, sin avisos");
  await page.click('.tab[data-view="students"]:visible');
  await openStudent(student.id);
  await clearNotices();
  const messageIs = (text) =>
    page.waitForFunction((t) => document.querySelector("#student-group-form .submission-meta")?.textContent === t, text, { timeout: 10_000 });
  held = await holdRoute(page, actions[2].url, "No se pudo quitar");
  await actions[2].run();
  await held.release();
  await messageIs("No se pudo quitar");
  await actions[2].run();
  await messageIs("Estudiante removido del grupo");
  assert((await toasts()).length === 0, `no debía haber avisos, vi ${JSON.stringify(await toasts())}`);

  step("admin: un rechazo conserva el curso y el grupo elegidos");
  await apiPost(page, "/api/academic/courses", { name: "Curso Otro", term: "2028" });
  await apiPost(page, `/api/academic/courses/${COURSE}/groups`, { name: "Grupo 3" });
  await page.reload();
  await page.waitForLoadState("networkidle");
  await page.click('.tab[data-view="students"]:visible');
  await openStudent(student.id);
  for (const [selector, name, url] of [
    ["#student-course-form", "course_id", actions[0].url],
    ["#student-group-form", "group_id", actions[3].url],
  ]) {
    const select = page.locator(`${selector} select[name="${name}"]`);
    const options = await select.locator("option").evaluateAll((items) => items.map((option) => option.value));
    assert(options.length > 1, `${name}: debía haber más de una opción, vi ${JSON.stringify(options)}`);
    await select.selectOption(options.at(-1));
    held = await holdRoute(page, url, `Rechazo de ${name}`);
    await page.click(`${selector} button[type="submit"]`);
    await held.release();
    await messageIs(`Rechazo de ${name}`);
    assert((await select.inputValue()) === options.at(-1), `${name}: debía quedar la opción elegida, vi "${await select.inputValue()}"`);
  }

  step("admin: si se inscribe pero no se pueden recargar los datos, lo dice en la ficha o con un aviso");
  const reloadFailed = "Se guardó, pero no se pudieron actualizar los datos. Recargá la página.";
  await clearNotices();
  (await holdRoute(page, "**/api/academic/context", "No se pudo recargar")).open();
  await page.click('#student-course-form button[type="submit"]');
  await messageIs(reloadFailed);
  assert((await toasts()).length === 0, `no debía haber avisos, vi ${JSON.stringify(await toasts())}`);
  held = await holdRoute(page, "**/api/academic/context", "No se pudo recargar");
  await page.click('#student-group-form button[type="submit"]');
  await held.arrived;
  await back();
  await openStudent(other.id);
  await held.release();
  await page.waitForSelector(".toast", { timeout: 10_000 });
  assert((await toasts()).join("|") === reloadFailed, `debía haber un solo aviso, vi ${JSON.stringify(await toasts())}`);
  assert((await messages()) === "", `la otra ficha no debía mostrar mensajes, vi "${await messages()}"`);

  step("admin: la nota que se está escribiendo sigue cuando termina otra acción y se guarda una sola vez");
  await page.reload();
  await page.waitForLoadState("networkidle");
  await page.click('.tab[data-view="students"]:visible');
  await openStudent(student.id);
  await first.waitFor();
  await clearNotices();
  held = await holdRoute(page, "**/api/academic/courses/*/members");
  await page.click('#student-course-form button[type="submit"]');
  await held.arrived;
  await first.fill("5");
  posted.length = 0;
  await held.release();
  await refreshed("Estudiante inscrito");
  assert((await first.inputValue()) === "5" && (await focused(first)), `la nota debía conservar el valor y el foco, vi "${await first.inputValue()}"`);
  assert(posted.length === 0, `redibujar no debía guardar la nota, vi ${JSON.stringify(posted)}`);
  await first.blur();
  await pointsAre("9 / 20");
  assert(posted.length === 1 && posted[0].raw_points === 5, `la nota debía guardarse una sola vez, vi ${JSON.stringify(posted)}`);

  step("admin: la ficha se desplaza a la sección solo al abrirla");
  await back();
  await page.setViewportSize({ width: 1280, height: 500 });
  await page.evaluate(() => {
    window.scrolled = [];
    const original = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (...args) {
      window.scrolled.push(this.id);
      return original.apply(this, args);
    };
  });
  await openStudent(student.id);
  await page.waitForFunction(() => window.scrolled.includes("student-profile-panel"), null, { timeout: 10_000 });
  await first.waitFor();
  await clearNotices();
  held = await holdRoute(page, actions[3].url);
  await page.click('#student-group-form button[type="submit"]');
  await held.arrived;
  await first.fill("6");
  await first.evaluate((el) => el.scrollIntoView({ block: "center" }));
  await page.evaluate(() => (window.scrolled = []));
  await held.release();
  await refreshed("Estudiante asignado a grupo");
  await page.waitForTimeout(800);
  const visible = await first.evaluate((el) => {
    const box = el.getBoundingClientRect();
    return box.top >= 0 && box.bottom <= window.innerHeight;
  });
  assert(visible, "la nota que se está escribiendo debía seguir a la vista");
  assert((await page.evaluate(() => window.scrolled.length)) === 0, "redibujar no debía desplazar la ficha");
  await first.blur();
  await pointsAre("10 / 20");

  step("admin: al dar de baja del curso se van sus notas, sin guardar la que se estaba escribiendo");
  await apiPost(page, `/api/academic/courses/${COURSE}/members`, { user_id: other.id });
  await page.reload();
  await page.waitForLoadState("networkidle");
  await page.click('.tab[data-view="students"]:visible');
  await openStudent(other.id);
  await first.waitFor();
  held = await holdRoute(page, "**/api/academic/courses/*/members/remove");
  await page.click(`#student-groups-panel [data-unenroll][data-course-id="${COURSE}"]`);
  await held.arrived;
  await first.fill("3");
  posted.length = 0;
  await held.release();
  await refreshed("Estudiante dado de baja del curso");
  await messageIs("Estudiante dado de baja del curso");
  assert((await page.locator(`#student-grades-panel [data-component-id="${itemIds[0]}"]`).count()) === 0, "las notas del curso no debían seguir en la ficha");
  await page.waitForTimeout(300);
  assert(posted.length === 0, `la nota a medio escribir no debía guardarse, vi ${JSON.stringify(posted)}`);

  step("admin: al dar de baja de un curso queda la nota que se está escribiendo en otro");
  for (const id of [COURSE, extra.id]) await apiPost(page, `/api/academic/courses/${id}/members`, { user_id: other.id });
  await page.reload();
  await page.waitForLoadState("networkidle");
  await page.click('.tab[data-view="students"]:visible');
  await openStudent(other.id);
  await first.waitFor();
  const extraCard = page.locator(`#student-grades-panel [data-grade-course="${extra.id}"]`);
  assert((await extraCard.count()) === 1, "debían verse los dos cursos");
  held = await holdRoute(page, "**/api/academic/courses/*/members/remove");
  await page.click(`#student-groups-panel [data-unenroll][data-course-id="${extra.id}"]`);
  await held.arrived;
  await first.fill("3");
  posted.length = 0;
  await held.release();
  await refreshed("Estudiante dado de baja del curso");
  assert((await extraCard.count()) === 0, "el curso del que salió no debía seguir en las notas");
  assert((await first.inputValue()) === "3" && (await focused(first)), `la nota del otro curso debía conservar el valor y el foco, vi "${await first.inputValue()}"`);
  assert(posted.length === 0, `dar de baja no debía guardar la nota, vi ${JSON.stringify(posted)}`);
  await first.blur();
  await pointsAre("3 / 20");
  assert(posted.length === 1 && posted[0].raw_points === 3, `la nota debía guardarse una sola vez al salir, vi ${JSON.stringify(posted)}`);

  step("admin: inscribir y dar de baja actualizan los puntos y las notas");
  const third = await apiPost(page, "/api/users", { display_name: "Tercera Persona", email: "tercera@quantify.local", password: "tercera-clave-123", role: "estudiante" });
  await page.reload();
  await page.waitForLoadState("networkidle");
  await page.click('.tab[data-view="students"]:visible');
  await openStudent(third.id);
  await page.waitForLoadState("networkidle");
  const card = page.locator(`#student-grades-panel [data-grade-course="${COURSE}"]`);
  const unenroll = () => page.click(`#student-groups-panel [data-unenroll][data-course-id="${COURSE}"]`);
  const enroll = async () => {
    await page.selectOption('#student-course-form select[name="course_id"]', COURSE);
    await page.click('#student-course-form button[type="submit"]');
  };
  await clearNotices();
  await enroll();
  await refreshed("Estudiante inscrito");
  await messageIs("Estudiante inscrito");
  assert((await card.locator(".grade-input").count()) === 2, `el curso debía verse con sus notas, vi "${await card.textContent()}"`);
  assert((await points()) === "0 / 20", `los puntos debían sumar el curso, vi ${await points()}`);
  await clearNotices();
  await unenroll();
  await refreshed("Estudiante dado de baja del curso");
  await messageIs("Estudiante dado de baja del curso");
  assert((await points()) === "-", `sin cursos no debían quedar puntos, vi ${await points()}`);

  step("admin: si no se pueden recargar las notas, lo dice y la inscripción se ve igual");
  for (const [act, shown] of [[enroll, "attached"], [unenroll, "detached"]]) {
    (await holdRoute(page, "**/api/grades", "No se pudieron cargar las notas")).open();
    await clearNotices();
    await act();
    await page.waitForSelector(`#student-groups-panel [data-unenroll][data-course-id="${COURSE}"]`, { state: shown, timeout: 10_000 });
    await messageIs(reloadFailed);
    assert((await toasts()).length === 0, `no debía haber avisos, vi ${JSON.stringify(await toasts())}`);
  }
});
