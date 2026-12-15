import { ADMIN, TEACHER, apiPost, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8219";
const USERS = "#user-list";

await withE2E({ port: PORT, dbName: "quantify-tablas.db" }, async ({ login }) => {
  const { page } = await login(ADMIN, "admin");
  await apiPost(page, "/api/users", { email: "lucia@quantify.local", display_name: "Lucía Fernández", role: "estudiante", password: "lucia12345" });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab[data-view="users"]:visible');
  await page.waitForSelector(`${USERS} tbody tr`);
  const names = () => page.locator(`${USERS} tbody tr:not(.directory-detail-row) .directory-primary strong`).allTextContents();

  step("admin: busca un usuario sin tildes ni mayúsculas, tecla por tecla, y lo encuentra");
  const search = page.locator(`${USERS} [data-table-search]`);
  await search.click();
  await search.pressSequentially("LUCIA fernandez");
  assert((await search.inputValue()) === "LUCIA fernandez", `el buscador perdió texto: ${await search.inputValue()}`);
  assert(await search.evaluate((el) => document.activeElement === el), "el buscador debía conservar el foco");
  const found = await names();
  assert(found.length === 1 && found[0] === "Lucía Fernández", `debía encontrar solo a Lucía: ${JSON.stringify(found)}`);

  step("admin: búsqueda sin resultados muestra un mensaje y no muestra paginador");
  await search.fill("nadie-se-llama-asi");
  await page.waitForSelector(`${USERS} :text("Sin resultados")`);
  assert((await page.locator(`${USERS} .table-pager`).count()) === 0, "no debía haber paginador");
  await search.fill("");

  step("admin: ordena por usuario y cambia el sentido");
  const sortBy = (label) => page.click(`${USERS} [data-table-sort="${label}"]`);
  const sorted = (list, dir) => list.every((name, i) => i === 0 || dir * list[i - 1].localeCompare(name, "es", { sensitivity: "base" }) <= 0);
  await sortBy("Usuario");
  const asc = await names();
  assert(asc.length > 2 && sorted(asc, 1), `debía quedar ascendente: ${JSON.stringify(asc)}`);
  await sortBy("Usuario");
  const desc = await names();
  assert(sorted(desc, -1) && desc[0] === asc.at(-1), `debía quedar descendente: ${JSON.stringify(desc)}`);
  assert((await page.getAttribute(`${USERS} th:has([data-table-sort="Usuario"])`, "aria-sort")) === "descending", "aria-sort debía ser descending");

  step("admin: abre un detalle, ordena por rol y el detalle sigue pegado a su fila con lo escrito");
  const lucia = page.locator(`${USERS} tbody tr:has(strong:text-is("Lucía Fernández"))`);
  await lucia.locator('[data-user-action="reset"]').click();
  await page.fill(`${USERS} .directory-detail-row input[name="password"]`, "borrador123");
  await sortBy("Rol");
  assert((await page.locator(`${USERS} .directory-detail-row`).count()) === 1, "debía haber un solo detalle");
  const next = await lucia.evaluate((tr) => tr.nextElementSibling?.className);
  assert(next === "directory-detail-row", `el detalle debía seguir a la fila de Lucía (vi ${next})`);
  assert((await page.inputValue(`${USERS} .directory-detail-row input[name="password"]`)) === "borrador123", "debía conservar lo escrito");
  await page.click(`${USERS} [data-user-cancel]`);

  step("docente: busca una entrega por práctica sin tildes, combinada con el filtro de grupo");
  const { page: tPage } = await login(TEACHER, "docente");
  await tPage.click('.tab.teacher-only[data-view="submissions"]');
  await tPage.waitForSelector("#submission-list .submission-item");
  const practice = (await tPage.locator("#submission-list .submission-item strong").first().textContent()).split(" — ").at(-1).trim();
  const fold = (s) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const sub = tPage.locator("#submission-search");
  await sub.click();
  await sub.pressSequentially(fold(practice).toUpperCase());
  assert(await sub.evaluate((el) => document.activeElement === el), "el buscador de entregas debía conservar el foco");
  const items = await tPage.locator("#submission-list .submission-item strong").allTextContents();
  assert(items.length > 0 && items.every((t) => fold(t).includes(fold(practice))), `solo debían quedar entregas de ${practice}: ${JSON.stringify(items)}`);
  assert((await tPage.locator("#submission-list .submission-group h4").count()) > 0, "debía conservar la agrupación por curso");
  const group = await tPage.locator('#submission-filter-group option:not([value=""])').first().getAttribute("value");
  await tPage.selectOption("#submission-filter-group", group);
  assert((await sub.inputValue()) === fold(practice).toUpperCase(), "filtrar por grupo no debía borrar la búsqueda");
  const filtered = await tPage.locator("#submission-list .submission-item strong").allTextContents();
  assert(filtered.every((t) => fold(t).includes(fold(practice))), `el filtro de grupo debía respetar la búsqueda: ${JSON.stringify(filtered)}`);
  await tPage.selectOption("#submission-filter-group", "");

  step("docente: busca por quien entregó y la tarjeta del subgrupo muestra su nombre");
  // La siembra no trae entregas con subgrupo: se suma una a la lista del cliente (el servidor no participa de la búsqueda).
  const withSubgroup = await tPage.evaluate(async () => {
    const { state } = await import("/state.js");
    const { renderSubmissionList } = await import("/submissions.js");
    const item = { ...state.submissions[0], id: "smoke-subgrupo", student_name: "Ramón Pérez", subgroup_number: 3, subgroup_name: null, member_count: 2 };
    state.submissions.push(item);
    renderSubmissionList();
    return item;
  });
  await sub.fill(fold(withSubgroup.student_name));
  const cards = await tPage.locator("#submission-list .submission-item").allTextContents();
  assert(cards.length > 0 && cards.every((t) => t.includes(`Entregó ${withSubgroup.student_name}`)), `cada tarjeta debía mostrar quién entregó: ${JSON.stringify(cards)}`);
  await sub.fill(`subgrupo ${withSubgroup.subgroup_number}`);
  assert((await tPage.locator(`#submission-list .submission-item[data-id="${withSubgroup.id}"]`).count()) === 1, "debía encontrarla por número de subgrupo");

  await sub.fill("zzzz");
  await tPage.waitForSelector('#submission-list :text("Sin resultados")');
});
