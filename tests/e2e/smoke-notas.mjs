import { STUDENT, TEACHER, assert, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";
const gradesLoaded = async (page, action) => {
  const [response] = await Promise.all([page.waitForResponse((r) => r.url().endsWith("/api/grades")), action()]);
  await response.finished();
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 100)));
};
const statusIs = (page, text) =>
  page.waitForFunction((t) => document.querySelector("#grade-status")?.textContent === t, text);

await withE2E({ port: process.env.E2E_PORT ?? "8221", dbName: "quantify-notas.db" }, async ({ login }) => {
  step("docente: crea una categoría de ítems iguales con dos ítems");
  const { page } = await login(TEACHER, "docente");
  page.on("dialog", (dialog) => dialog.accept());
  await page.click('.tab[data-view="gradebook"]:visible');
  await page.selectOption("#gradebook-course-filter", COURSE);
  await page.waitForSelector("#grade-category-form");
  await page.selectOption('#grade-category-form select[name="kind"]', "pregunta");
  await page.fill('#grade-category-form input[name="name"]', "Preguntas");
  await page.check('#grade-category-form input[name="equal_items"]');
  await page.fill('#grade-category-form input[name="total_points"]', "20");
  await page.click('#grade-category-form button[type="submit"]');
  await statusIs(page, "Categoría creada");
  for (const name of ["Pregunta 1", "Pregunta 2"]) {
    await page.fill("[data-item-create] input[name=\"name\"]", name);
    await page.fill("[data-item-create] input[name=\"max_points\"]", "10");
    await page.click("[data-item-create] button[type=\"submit\"]");
    await page.waitForSelector(`[data-item-edit] input[value="${name}"]`);
  }
  assert(!(await page.locator('[data-item-create] input[name="weight_points"]').count()), "con ítems iguales el aporte no se edita");

  step("docente: guardar un ítem o una nota no pisa lo que escribe en otro formulario");
  const second = page.locator("[data-item-edit]").nth(1).locator('input[name="name"]');
  await second.fill("Pregunta dos");
  await page.locator("[data-item-edit]").first().locator('input[name="max_points"]').fill("12");
  await page.locator("[data-item-edit]").first().locator('button[type="submit"]').click();
  await statusIs(page, "Ítem guardado");
  assert((await second.inputValue()) === "Pregunta dos", "el borrador del otro ítem debía conservarse");
  await page.locator("[data-item-edit]").first().locator('input[name="max_points"]').fill("10");
  await page.locator("[data-item-edit]").first().locator('button[type="submit"]').click();
  await page.waitForFunction(() => document.querySelector('[data-item-edit] input[name="max_points"]').getAttribute("value") === "10");

  step("docente: carga una nota y ve el total y el %");
  const card = page.locator("#teacher-gradebook tr[data-grade-card]").filter({ hasText: STUDENT.email });
  await card.locator(".grade-total").evaluate((cell) => { cell.dataset.kept = "1"; });
  await card.locator(".grade-input").first().fill("7");
  await card.locator(".grade-input").first().blur();
  await statusIs(page, "Nota guardada");
  assert((await card.locator(".grade-total").getAttribute("data-kept")) === "1", "el total debía actualizarse en el lugar");
  assert((await second.inputValue()) === "Pregunta dos", "guardar una nota no debía redibujar el esquema");
  const total = await card.locator(".grade-total").textContent();
  assert(total.includes("7 / 20") && total.includes("35 %"), `total inesperado: ${total}`);
  assert((await card.locator("[data-category-total]").first().textContent()).includes("35 %"), "el % por categoría");
  const cellTitle = await card.locator(".grade-input").first().getAttribute("title");
  assert(cellTitle.endsWith("lleva 7 / 10"), `la celda debía decir cuánto lleva: ${cellTitle}`);
  assert(
    (await page.locator("#teacher-gradebook thead th").filter({ hasText: "Pregunta 1" }).getAttribute("title")) === "sobre 10 · aporta 10",
    "el encabezado del ítem debía decir sobre cuánto es y cuánto aporta",
  );

  step("alumno: ve sus totales por categoría");
  const { page: student } = await login(STUDENT, "estudiante");
  await student.click('.tab[data-view="grades"]:visible');
  await student.waitForSelector("#student-grades .grade-total");
  const own = await student.locator("#student-grades").textContent();
  assert(own.includes("Preguntas") && own.includes("7 / 20") && own.includes("35 %"), `el alumno debía ver su nota: ${own}`);

  step("docente: vacía la celda y la nota se borra");
  await card.locator(".grade-input").first().fill("");
  await card.locator(".grade-input").first().blur();
  await statusIs(page, "Nota borrada");
  assert((await card.locator(".grade-total").textContent()).includes("0 / 20"), "la nota debía borrarse");

  step("docente: una nota fuera de escala se rechaza y la celda vuelve a lo guardado");
  await card.locator(".grade-input").first().fill("15");
  await card.locator(".grade-input").first().blur();
  await page.waitForSelector(".toast[data-kind=\"error\"]");
  assert((await card.locator(".grade-input").first().inputValue()) === "", "la celda debía volver a lo guardado");

  step("docente: carga desde la ficha del estudiante y ve el aviso");
  const studentId = await card.getAttribute("data-student-id");
  await gradesLoaded(page, () => page.click('.tab[data-view="students"]:visible'));
  await gradesLoaded(page, () => page.click(`[data-student-open][data-student-id="${studentId}"]`));
  const field = page.locator("#student-grades-panel .grade-input").first();
  await field.fill("5");
  await field.blur();
  await page.waitForSelector('.toast:has-text("Nota guardada")');
  await gradesLoaded(page, () => page.click('.tab[data-view="gradebook"]:visible'));

  step("docente: una nota mal escrita no se guarda y la celda vuelve a lo guardado");
  const cell = card.locator(".grade-input").first();
  await cell.click();
  await page.keyboard.press("Control+A");
  await page.keyboard.type("1e");
  await cell.blur();
  await page.waitForFunction(() => document.querySelector("#teacher-gradebook .grade-input")?.validationMessage.includes("no se guardó"));
  assert((await cell.inputValue()) === "5", `la celda debía volver a 5: ${await cell.inputValue()}`);

  step("docente: escribe en una celda, tabula y escribe en la siguiente sin perder nada");
  const slowGrades = (route) => setTimeout(() => route.continue(), 500);
  await page.route("**/api/grades", slowGrades);
  await cell.click();
  await page.keyboard.press("Control+A");
  await page.keyboard.type("6");
  await page.keyboard.press("Tab");
  await page.keyboard.type("4");
  await statusIs(page, "Nota guardada");
  assert(
    await page.evaluate((id) => {
      const active = document.activeElement;
      return active === document.querySelectorAll(`.grade-input[data-student-id="${id}"]`)[1] && active.value === "4";
    }, studentId),
    "la celda en la que se escribía debía conservar el foco y lo escrito",
  );
  await page.unroute("**/api/grades", slowGrades);
  await page.keyboard.press("Tab");
  await page.waitForFunction(async (id) => {
    const books = await (await fetch("/api/grades")).json();
    const scores = books.flatMap((b) => b.students).find((s) => s.student.id === id)?.scores ?? [];
    return scores.map((s) => s.raw_points).join() === "6,4";
  }, studentId);
  await page.waitForFunction(
    (id) => document.querySelector(`[data-student-id="${id}"] .grade-total`)?.textContent.includes("10 / 20"),
    studentId,
  );

  step("docente: una nota fuera de escala vuelve al valor guardado");
  await cell.fill("15");
  await cell.blur();
  await page.waitForFunction((id) => document.querySelector(`.grade-input[data-student-id="${id}"]`)?.value === "6", studentId);
  const nextCell = card.locator(".grade-input").nth(1);
  await nextCell.fill("");
  await nextCell.blur();
  await statusIs(page, "Nota borrada");

  step("docente: renombra una categoría de aportes propios sin ítems");
  await page.fill('#grade-category-form input[name="name"]', "Informes");
  await page.selectOption('#grade-category-form select[name="kind"]', "informe");
  await page.click('#grade-category-form button[type="submit"]');
  await statusIs(page, "Categoría creada");
  const informes = page.locator("[data-category-edit]").nth(1);
  await informes.locator('input[name="name"]').fill("Informes de laboratorio");
  await informes.locator('button[type="submit"]').click();
  await statusIs(page, "Categoría guardada");

  step("docente: renombrar un ítem no redondea su aporte guardado");
  const newReport = page.locator('[data-item-create][data-category-id]').nth(1);
  await newReport.locator('input[name="name"]').fill("Informe 1");
  await newReport.locator('input[name="max_points"]').fill("10");
  await newReport.locator('input[name="weight_points"]').fill("0.014999999999");
  await newReport.locator('button[type="submit"]').click();
  await statusIs(page, "Ítem creado");
  const informe = page.locator("[data-item-edit]").filter({ has: page.locator('input[value="Informe 1"]') });
  await informe.locator('input[name="name"]').fill("Informe uno");
  const [put] = await Promise.all([
    page.waitForRequest((r) => r.method() === "PUT" && r.url().includes("/api/grades/components/")),
    informe.locator('button[type="submit"]').click(),
  ]);
  assert(put.postDataJSON().weight_points === 0.014999999999, `el aporte se redondeó: ${put.postData()}`);
  await statusIs(page, "Ítem guardado");
  await page.locator('[data-category-delete]').nth(1).click();
  await statusIs(page, "Categoría borrada");

  step("docente: borrar con notas que no vio se rechaza y recarga");
  const secondItem = await page.locator("[data-item-edit]").nth(1).getAttribute("data-item-edit");
  await page.evaluate(
    async ([component_id, student_id]) => {
      const { postJson } = await import("/api.js");
      await postJson("/api/grades/scores", { component_id, student_id, raw_points: 3 });
    },
    [secondItem, studentId],
  );
  await page.click("[data-category-delete]");
  await page.waitForFunction(() => document.querySelector("#grade-status")?.textContent.startsWith("Hay 2 notas cargadas"));
  assert(await page.locator("[data-category-edit]").count(), "la categoría no debía borrarse");

  step("docente: borra un ítem y la categoría");
  await page.click("[data-item-delete]");
  await statusIs(page, "Ítem borrado");
  await page.click("[data-category-delete]");
  await statusIs(page, "Categoría borrada");
  assert(!(await page.locator("[data-category-edit]").count()), "la categoría debía borrarse");
});
