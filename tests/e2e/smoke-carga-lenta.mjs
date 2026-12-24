import { TEACHER, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8238";
const CONTEXT = "**/api/academic/context";
const FAILURE = "No se pudieron cargar los cursos";
const failed = { status: 500, contentType: "application/json", body: JSON.stringify({ error: FAILURE }) };
const VIEWS = {
  gradebook: ["#gradebook-course-filter option:checked", "#teacher-gradebook > section"],
  attendance: ["#attendance-course option:checked", "#attendance-group option:nth-child(2)", "#attendance-grid .attendance-cell"],
  students: ["#student-directory [data-student-open]"],
  groups: ["#group-directory [data-group-open]"],
  courses: ["#course-catalog [data-course-open]"],
};

await withE2E({ port: PORT, dbName: "quantify-carga-lenta.db" }, async ({ login, session }) => {
  const { page } = await login(TEACHER, "docente");
  await page.waitForLoadState("networkidle");

  const click = (view) => page.click(`.tab[data-view="${view}"]:visible`);
  const drawn = async (view) => {
    await page.waitForSelector(`#${view}-view.active`);
    for (const selector of VIEWS[view]) await page.waitForSelector(selector, { state: "attached", timeout: 10_000 });
  };
  const toasts = () => page.locator(".toast span").allTextContents();
  const noErrors = async (when) => {
    const shown = [...(await toasts()), ...session.pageErrors];
    assert(shown.length === 0, `${when} no debía verse ningún error, vi ${shown.join(" | ")}`);
  };
  const reloadHeld = async () => {
    const { promise, resolve } = Promise.withResolvers();
    let requests = 0;
    await page.route(CONTEXT, async (route) => {
      requests += 1;
      const response = await promise;
      if (response) await route.fulfill(response);
      else await route.continue();
    });
    await page.reload();
    await page.waitForSelector("#app-shell:not(.hidden)");
    await page.waitForSelector("#submissions-view.active");
    return {
      release: resolve,
      requests: () => requests,
      done: () => page.unroute(CONTEXT),
    };
  };

  for (const view of Object.keys(VIEWS)) {
    step(`${view}: se abre antes de que lleguen los cursos`);
    const context = await reloadHeld();
    await click(view);
    await page.waitForSelector(`#${view}-view.active`);
    await noErrors(`con los cursos demorados, en ${view}`);
    const early = await page.locator(`#${view}-view`).innerText();
    assert(!/No hay /.test(early), `${view} no debía decir que no hay datos antes de cargarlos`);
    context.release();
    await drawn(view);
    await noErrors(`al llegar los cursos, en ${view}`);
    assert(context.requests() === 1, `abrir ${view} debía esperar el pedido en curso, hubo ${context.requests()}`);
    await context.done();
  }

  step("filtrar la asistencia antes de que carguen los cursos no dice que no hay");
  const filtering = await reloadHeld();
  await click("attendance");
  for (const filter of ["#attendance-missed-any", "#attendance-closed-only", "#attendance-closed-only"]) {
    await page.click(filter);
    const claimed = await page.locator("#attendance-grid").innerText();
    assert(claimed === "", `${filter} no debía dibujar nada sin datos, vi "${claimed}"`);
  }
  filtering.release();
  await page.waitForSelector("#attendance-grid .attendance-grid");
  await page.waitForLoadState("networkidle");
  const filtered = await page.evaluate(async () => {
    const [{ state }, { filterAttendanceRows }] = await Promise.all([import("/state.js"), import("/attendance.js")]);
    const { students } = state.gradebooks.find((book) => book.course.id === document.querySelector("#attendance-course").value);
    const names = (rows) => rows.map((row) => row.student.email);
    return {
      all: names(students),
      expected: names(filterAttendanceRows(students, { missedAny: true, closedOnly: true })),
      seen: [...document.querySelectorAll("#attendance-grid tbody th small")].map((email) => email.textContent),
    };
  });
  assert(filtered.expected.length < filtered.all.length, "algún estudiante debía quedar afuera del filtro");
  assert(JSON.stringify(filtered.seen) === JSON.stringify(filtered.expected), `la grilla debía respetar los filtros elegidos, vi ${JSON.stringify(filtered)}`);
  await noErrors("al filtrar la asistencia");
  await filtering.done();

  step("a un docente sin cursos, filtrar la asistencia le sigue diciendo que no hay");
  await page.route("**/api/grades", (route) => route.fulfill({ json: [] }));
  await click("attendance");
  await page.waitForSelector('#attendance-grid:has-text("No hay cursos cargados.")');
  await page.click("#attendance-missed-any");
  assert((await page.locator("#attendance-grid").innerText()) === "No hay cursos cargados.", "el mensaje debía seguir al filtrar");
  await page.unroute("**/api/grades");

  step("si el docente se va a otra vista, no lo trae de vuelta");
  const context = await reloadHeld();
  await click("groups");
  await click("submissions");
  context.release();
  await page.waitForSelector(VIEWS.groups[0], { state: "attached" });
  await page.waitForLoadState("networkidle");
  assert((await page.locator(".view.active").getAttribute("id")) === "submissions-view", "Entregas debía seguir abierta");
  await noErrors("al pasar de Grupos a Entregas");
  await context.done();

  step("un pedido que falla muestra un solo aviso, aunque lo esperen varias vistas");
  let lists = 0;
  const countLists = (request) => (lists += request.url().endsWith("/api/submissions") ? 1 : 0);
  page.on("request", countLists);
  const failing = await reloadHeld();
  for (const view of ["groups", "courses", "students", "submissions"]) await click(view);
  failing.release(failed);
  await page.waitForSelector(".toast");
  await page.waitForLoadState("networkidle");
  const notices = await toasts();
  assert(notices.length === 1 && notices[0] === FAILURE, `debía verse un solo aviso, vi ${notices.join(" | ")}`);
  assert(failing.requests() === 1, `los clics debían compartir el pedido, hubo ${failing.requests()}`);
  assert(lists === 2, `el inicio debía detenerse si los cursos no cargan: esperaba 2 pedidos de entregas (inicio y clic), hubo ${lists}`);
  page.off("request", countLists);
  await failing.done();

  step("si los cursos no cargan, cada clic vuelve a pedirlos");
  await page.route(CONTEXT, (route) => route.fulfill(failed));
  await page.reload();
  await page.waitForSelector(`.toast:has-text("${FAILURE}")`);
  await page.evaluate(() => document.querySelectorAll(".toast").forEach((toast) => toast.remove()));
  await click("groups");
  await page.waitForSelector(".toast", { timeout: 10_000 });
  const shown = await toasts();
  assert(shown.length === 1 && shown[0] === FAILURE, `debía verse el mensaje del servidor, vi ${shown.join(" | ")}`);
  await page.unroute(CONTEXT);
  await click("groups");
  await drawn("groups");
});
