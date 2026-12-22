import { STUDENT, TEACHER, assert, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";
const NOTICE = "Resultado publicado: los alumnos ven los cambios.";
const statusIs = (page, text) =>
  page.waitForFunction((t) => document.querySelector("#grade-status")?.textContent === t, text);

async function studentGrades(login) {
  const { page, context } = await login(STUDENT, "estudiante");
  await page.click('.tab[data-view="grades"]:visible');
  await page.waitForSelector("#student-grades .grade-total");
  const text = await page.locator("#student-grades").textContent();
  await context.close();
  return text;
}

await withE2E({ port: process.env.E2E_PORT ?? "8227", dbName: "quantify-escala-estado.db" }, async ({ login }) => {
  step("docente: crea una categoría con mínimo y dos ítems");
  const { page } = await login(TEACHER, "docente");
  const dialogs = [];
  page.on("dialog", (dialog) => {
    dialogs.push(dialog.message());
    dialog.accept();
  });
  await page.click('.tab[data-view="gradebook"]:visible');
  await page.selectOption("#gradebook-course-filter", COURSE);
  await page.waitForSelector("#grade-category-form");
  await page.selectOption('#grade-category-form select[name="kind"]', "pregunta");
  await page.fill('#grade-category-form input[name="name"]', "Preguntas");
  await page.check('#grade-category-form input[name="equal_items"]');
  await page.fill('#grade-category-form input[name="total_points"]', "20");
  await page.fill('#grade-category-form input[name="min_pct"]', "50");
  await page.click('#grade-category-form button[type="submit"]');
  await statusIs(page, "Categoría creada");
  for (const name of ["Pregunta 1", "Pregunta 2"]) {
    await page.fill('[data-item-create] input[name="name"]', name);
    await page.fill('[data-item-create] input[name="max_points"]', "10");
    await page.click('[data-item-create] button[type="submit"]');
    await page.waitForSelector(`[data-item-edit] input[value="${name}"]`);
  }
  assert((await page.locator('[data-category-edit] input[name="min_pct"]').inputValue()) === "50", "el mínimo debía guardarse");

  step("docente: guarda la escala UdelaR desde la plantilla");
  const scale = page.locator('[data-list-form="scale"]');
  await scale.locator('[data-template="0-12"]').click();
  assert((await scale.locator("tr[data-row]").count()) === 13, "la plantilla 0–12 tiene 13 cortes");
  await scale.locator('[data-template="udelar"]').click();
  assert((await scale.locator("tr[data-row]").count()) === 6, "la plantilla UdelaR tiene 6 cortes");
  assert(!(await scale.locator("[data-row-up], [data-row-down]").count()), "la escala se ordena por el %, sin subir/bajar");
  const [scalePut] = await Promise.all([
    page.waitForRequest((r) => r.method() === "PUT" && r.url().endsWith("/scale")),
    scale.locator('button[type="submit"]').click(),
  ]);
  assert(scalePut.postDataJSON().items[0].label === "Excelente", `escala enviada: ${scalePut.postData()}`);
  await statusIs(page, "Escala guardada");

  step("docente: guarda los estados del curso");
  const outcomes = page.locator('[data-list-form="outcomes"]');
  for (const [label, min] of [["Reprueba", "0"], ["Exonera", "80"], ["Gana el curso", "50"]]) {
    await outcomes.locator("[data-row-add]").click();
    const row = outcomes.locator("tr[data-row]").last();
    await row.locator('input[name="label"]').fill(label);
    await row.locator('input[name="min_pct"]').fill(min);
  }
  await outcomes.locator("tr[data-row]").first().locator("[data-row-down]").click();
  await outcomes.locator("tr[data-row]").nth(1).locator("[data-row-down]").click();
  const [outcomesPut] = await Promise.all([
    page.waitForRequest((r) => r.method() === "PUT" && r.url().endsWith("/outcomes")),
    outcomes.locator('button[type="submit"]').click(),
  ]);
  const sent = outcomesPut.postDataJSON().items.map((o) => `${o.label}:${o.min_pct}`).join();
  assert(sent === "Exonera:80,Gana el curso:50,Reprueba:0", `estados enviados: ${sent}`);
  await statusIs(page, "Estados guardados");
  assert((await outcomes.locator("tr[data-row]").count()) === 3, "los estados debían quedar en la tabla");

  step("docente: la libreta muestra nota, estado y el mínimo que falta");
  const card = page.locator("#teacher-gradebook tr[data-grade-card]").filter({ hasText: STUDENT.email });
  await card.locator(".grade-input").first().fill("9");
  await card.locator(".grade-input").first().blur();
  await statusIs(page, "Nota guardada");
  const scaleCell = await card.locator("[data-grade-scale]").textContent();
  const outcomeCell = await card.locator("[data-grade-outcome]").textContent();
  assert(scaleCell === "Insuficiente (no aprobatoria)", `nota inesperada: ${scaleCell}`);
  assert(outcomeCell.startsWith("Reprueba") && outcomeCell.includes("Falta mínimo en Preguntas (45 % de 50 %)"), `estado inesperado: ${outcomeCell}`);
  assert(!(await page.locator("[data-published-notice]").count()), "sin publicar no debía haber aviso");

  step("alumno: sin publicar no ve nota ni estado");
  const hidden = await studentGrades(login);
  assert(hidden.includes("9 / 20") && !hidden.includes("Nota:") && !hidden.includes("Reprueba") && !hidden.includes("Falta mínimo"), `el alumno vio el juicio: ${hidden}`);

  step("docente: publica el resultado final");
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(`[data-course-open][data-course-id="${COURSE}"]`);
  await page.check('#course-profile-form input[name="results_published"]');
  const nameField = page.locator('#course-profile-form input[name="name"]');
  const courseName = await nameField.inputValue();
  await nameField.fill("   ");
  await page.click('#course-profile-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelector("#course-profile-form .submission-meta")?.textContent === "nombre es requerido");
  assert(await page.locator('#course-profile-form input[name="results_published"]').isChecked(), "un error al guardar no debía desmarcar la casilla");
  assert((await nameField.inputValue()) === "   ", "un error al guardar no debía borrar lo escrito");
  await nameField.fill(courseName);
  await page.click('#course-profile-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelector("#course-profile-form .submission-meta")?.textContent === "Cambios guardados");
  assert(await page.locator('#course-profile-form input[name="results_published"]').isChecked(), "la casilla debía quedar marcada");

  step("alumno: con el resultado publicado ve nota, estado y el mínimo");
  const shown = await studentGrades(login);
  assert(
    shown.includes("Nota: Insuficiente (no aprobatoria)") && shown.includes("Estado: Reprueba") && shown.includes("Falta mínimo en Preguntas"),
    `el alumno debía ver el juicio: ${shown}`,
  );

  step("docente: con el resultado publicado ve el aviso, cambia una nota sin confirmar");
  const [grades] = await Promise.all([
    page.waitForResponse((r) => r.url().endsWith("/api/grades")),
    page.click('.tab[data-view="gradebook"]:visible'),
  ]);
  await grades.finished();
  await page.waitForSelector("#teacher-gradebook [data-published-notice]");
  assert((await page.locator("#teacher-gradebook [data-published-notice]").textContent()) === NOTICE, "aviso de la libreta");
  assert((await page.locator("#grade-schema [data-published-notice]").textContent()) === NOTICE, "aviso del esquema");
  const before = dialogs.length;
  await card.locator(".grade-input").nth(1).fill("8");
  await card.locator(".grade-input").nth(1).blur();
  await statusIs(page, "Nota guardada");
  assert(dialogs.length === before, "guardar una celda no debía pedir confirmación");
  assert((await card.locator("[data-grade-scale]").textContent()) === "Muy bueno (aprobatoria)", "la nota debía actualizarse");
  assert((await card.locator("[data-grade-outcome]").textContent()) === "Exonera", "el estado debía actualizarse");

  step("docente: guardar la escala con el resultado publicado pide confirmar");
  await page.locator('[data-list-form="scale"] button[type="submit"]').click();
  await statusIs(page, "Escala guardada");
  assert(dialogs.at(-1)?.startsWith(NOTICE), `debía confirmar: ${dialogs.at(-1)}`);
});
