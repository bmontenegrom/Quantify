import { STUDENT, TEACHER, assert, cancelDemoSubmission, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";
const PRACTICE = "p1-estadistica";
const WARNING = "Esta práctica no tiene un ítem de informe en el esquema de calificación; vinculalo para calificar el informe.";
const statusIs = (page, text) =>
  page.waitForFunction((t) => document.querySelector("#grade-status")?.textContent === t, text);

await withE2E({ port: process.env.E2E_PORT ?? "8225", dbName: "quantify-informes-calificados.db" }, async ({ login }) => {
  step("estudiante: entrega la práctica");
  const { page: sPage } = await login(STUDENT, "estudiante");
  await cancelDemoSubmission(sPage, PRACTICE);
  const created = await sPage.evaluate(
    async ({ courseId, practiceId }) => {
      const me = await (await fetch("/api/auth/me")).json();
      const { courses } = await (await fetch("/api/academic/context")).json();
      const course = courses.find((c) => c.id === courseId);
      const headers = { "content-type": "application/json", "x-csrf-token": me.csrf_token };
      const table = await fetch(`/api/academic/groups/${course.groups[0].id}/practice-subgroup`, {
        method: "POST",
        headers,
        body: JSON.stringify({ practice_id: practiceId, subgroup_number: 1 }),
      });
      if (!table.ok) return { error: `practice-subgroup: ${await table.text()}` };
      const def = await (await fetch(`/api/practices/${practiceId}/definition`)).json();
      const count = def.determinations?.count ?? def.parts?.find((p) => p.determinations)?.determinations.count;
      const measurements = def.quantities.map((q) => {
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
      });
      const response = await fetch("/api/submissions/form", {
        method: "POST",
        headers,
        body: JSON.stringify({ course_id: course.id, group_id: course.groups[0].id, practice_id: practiceId, subgroup_number: 1, measurements }),
      });
      return response.ok ? { id: (await response.json()).id, studentId: me.user.id } : { error: await response.text() };
    },
    { courseId: COURSE, practiceId: PRACTICE },
  );
  assert(!created.error, `no se pudo crear la entrega: ${created.error}`);

  const { page } = await login(TEACHER, "docente");
  const gradesLoaded = async (action) => {
    const [response] = await Promise.all([page.waitForResponse((r) => r.url().endsWith("/api/grades")), action()]);
    await response.finished();
  };
  page.on("dialog", (dialog) => dialog.accept());
  const openReview = async () => {
    await page.click('.tab.teacher-only[data-view="submissions"]');
    await page.click(`.submission-item[data-id="${created.id}"]`);
    await page.waitForSelector(".review-form");
  };
  const review = async (status, points) => {
    await page.selectOption('.review-form select[name="status"]', status);
    await page.fill('.review-form input[name="score"]', points);
    const [response] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith(`/api/submissions/${created.id}/review`)),
      page.click('.review-form button:has-text("Guardar correccion")'),
    ]);
    assert(response.ok(), `la revisión debía guardarse: ${await response.text()}`);
  };
  const informeScore = () =>
    page.evaluate(async ({ courseId, studentId }) => {
      const books = await (await fetch("/api/grades")).json();
      const book = books.find((b) => b.course.id === courseId);
      const item = book.categories.flatMap((c) => c.items).find((i) => i.practice_id);
      return book.students.find((s) => s.student.id === studentId).scores.find((s) => s.component_id === item.id);
    }, { courseId: COURSE, studentId: created.studentId });

  step("docente: sin ítem vinculado la revisión avisa y no pide puntos");
  await openReview();
  const form = (await page.locator(".review-form").textContent()) ?? "";
  assert(form.includes(WARNING), `debía aparecer el aviso: ${form}`);
  assert(!(await page.locator('.review-form input[name="score"]').count()), "sin ítem no debía haber campo de puntos");

  step("docente: crea un ítem de informe vinculado a la práctica");
  await page.click('.tab[data-view="gradebook"]:visible');
  await page.selectOption("#gradebook-course-filter", COURSE);
  await page.waitForSelector("#grade-category-form");
  await page.selectOption('#grade-category-form select[name="kind"]', "informe");
  await page.fill('#grade-category-form input[name="name"]', "Informes");
  await page.click('#grade-category-form button[type="submit"]');
  await statusIs(page, "Categoría creada");
  const newItem = page.locator("[data-item-create]").last();
  await newItem.locator('input[name="name"]').fill("Informe P1");
  await newItem.locator('input[name="max_points"]').fill("10");
  await newItem.locator('input[name="weight_points"]').fill("10");
  await newItem.locator('select[name="practice_id"]').selectOption(PRACTICE);
  await newItem.locator('button[type="submit"]').click();
  await statusIs(page, "Ítem creado");
  const linked = page.locator("[data-item-edit]").filter({ has: page.locator('input[value="Informe P1"]') }).locator('select[name="practice_id"]');
  assert((await linked.inputValue()) === PRACTICE, "el ítem debía quedar vinculado a la práctica");
  assert(
    !(await page.locator(`[data-item-create] select[name="practice_id"] option[value="${PRACTICE}"]`).count()),
    "una práctica ya vinculada no debía ofrecerse para otro ítem",
  );

  step("docente: revisa como observada con 7 y no llega a la libreta");
  await openReview();
  assert((await page.locator('.review-form input[name="score"]').getAttribute("max")) === "10", "el máximo debía ser el del ítem");
  assert(((await page.locator(".review-form").textContent()) ?? "").includes("de 10"), "debía decir «de 10»");
  await review("observada", "7");
  assert((await informeScore())?.raw_points == null, "con la revisión observada la nota no debía llegar a la libreta");
  await sPage.reload();
  await sPage.click('.tab.student-only[data-view="submissions"]');
  await sPage.click(`.submission-item[data-id="${created.id}"]`);
  await sPage.waitForSelector("#submission-detail-body");
  assert(!(await sPage.locator(".teacher-comment-score").count()), "el alumno no debía ver los puntos de una revisión observada");

  step("docente: aprueba con 7 y la libreta lo muestra del informe");
  await review("aprobada", "7");
  await gradesLoaded(() => page.click('.tab[data-view="gradebook"]:visible'));
  const card = page.locator("#teacher-gradebook tr[data-grade-card]").filter({ hasText: STUDENT.email });
  const cell = card.locator(".grade-input").first();
  await page.waitForFunction((email) => {
    const row = [...document.querySelectorAll("#teacher-gradebook tr[data-grade-card]")].find((r) => r.textContent.includes(email));
    return row?.querySelector(".grade-input").value === "7";
  }, STUDENT.email);
  assert((await cell.inputValue()) === "7", `la celda debía tener 7: ${await cell.inputValue()}`);
  assert(await card.locator(".grade-source").first().isVisible(), "debía verse la marca «del informe»");

  step("docente: cambia a mano a 8 y re-revisar con 9 no la pisa");
  await cell.fill("8");
  await cell.blur();
  await statusIs(page, "Nota guardada");
  assert(!(await card.locator(".grade-source").first().isVisible()), "la nota manual no debía llevar la marca");
  await openReview();
  await review("aprobada", "9");
  const kept = await informeScore();
  assert(kept.raw_points === 8 && kept.source === "manual", `la nota manual debía seguir en 8: ${JSON.stringify(kept)}`);
  await page.waitForSelector('.review-form:has-text("tiene una nota manual en la libreta; no se reemplaza")');

  step("docente: vaciar la celda trae de vuelta la nota del informe");
  await gradesLoaded(() => page.click('.tab[data-view="gradebook"]:visible'));
  await page.waitForFunction((email) => {
    const row = [...document.querySelectorAll("#teacher-gradebook tr[data-grade-card]")].find((r) => r.textContent.includes(email));
    return row?.querySelector(".grade-input").value === "8";
  }, STUDENT.email);
  await cell.fill("");
  await cell.blur();
  await statusIs(page, "Se restauró la nota del informe");
  await page.waitForFunction((email) => {
    const row = [...document.querySelectorAll("#teacher-gradebook tr[data-grade-card]")].find((r) => r.textContent.includes(email));
    return row?.querySelector(".grade-input").value === "9";
  }, STUDENT.email);
  assert(await card.locator(".grade-source").first().isVisible(), "la nota vuelta debía llevar la marca");

  step("docente: cambiar el tipo de la categoría de informe pide confirmar");
  page.removeAllListeners("dialog");
  const asked = new Promise((resolve) => page.once("dialog", (dialog) => dialog.dismiss().then(() => resolve(dialog.message()))));
  const informes = page.locator("[data-category-edit]").filter({ has: page.locator('input[value="Informes"]') });
  await informes.locator('select[name="kind"]').selectOption("otro");
  await informes.locator('button[type="submit"]').click();
  const question = await asked;
  assert(question.includes("1 ítem deja de estar vinculado") && question.includes("1 nota"), `confirmación inesperada: ${question}`);
  page.on("dialog", (dialog) => dialog.accept());
  assert((await informeScore())?.source === "informe", "cancelar no debía cambiar nada");

  step("docente: desvincular un ítem con notas del informe pide confirmar");
  page.removeAllListeners("dialog");
  const unlinkAsked = new Promise((resolve) => page.once("dialog", (dialog) => dialog.dismiss().then(() => resolve(dialog.message()))));
  const linkedItem = page.locator("[data-item-edit]").filter({ has: page.locator('input[value="Informe P1"]') });
  await linkedItem.locator('select[name="practice_id"]').selectOption("");
  await linkedItem.locator('button[type="submit"]').click();
  const unlinkQuestion = await unlinkAsked;
  assert(unlinkQuestion.includes("Desvincular") && unlinkQuestion.includes("1 nota"), `confirmación inesperada: ${unlinkQuestion}`);
  page.on("dialog", (dialog) => dialog.accept());
  const stillLinked = await page.evaluate(async (courseId) => {
    const books = await (await fetch("/api/grades")).json();
    return books.find((b) => b.course.id === courseId).categories.flatMap((c) => c.items).some((i) => i.practice_id);
  }, COURSE);
  assert(stillLinked && (await informeScore())?.source === "informe", "cancelar debía conservar el vínculo y la nota");

  step("estudiante: ve la nota sobre el máximo del ítem");
  await sPage.reload();
  await sPage.click('.tab.student-only[data-view="submissions"]');
  await sPage.click(`.submission-item[data-id="${created.id}"]`);
  await sPage.waitForSelector(".teacher-comment-score");
  const note = await sPage.locator(".teacher-comment-score").textContent();
  assert(note.includes("Nota: 9 / 10"), `el alumno debía ver «Nota: 9 / 10»: ${note}`);

  step("estudiante: ve la nota de su libreta, no la de la revisión");
  const setCell = (raw) =>
    page.evaluate(async ({ courseId, studentId, raw }) => {
      const { postJson } = await import("/api.js");
      const books = await (await fetch("/api/grades")).json();
      const item = books.find((b) => b.course.id === courseId).categories.flatMap((c) => c.items).find((i) => i.practice_id);
      await postJson("/api/grades/scores", { component_id: item.id, student_id: studentId, raw_points: raw });
    }, { courseId: COURSE, studentId: created.studentId, raw });
  await setCell(6);
  await sPage.reload();
  await sPage.click('.tab.student-only[data-view="submissions"]');
  await sPage.click(`.submission-item[data-id="${created.id}"]`);
  await sPage.waitForSelector(".teacher-comment-score");
  const own = await sPage.locator(".teacher-comment-score").textContent();
  assert(own.includes("Nota: 6 / 10"), `el alumno debía ver la nota de la libreta: ${own}`);
  await setCell(null);

  step("docente: sin ítem vinculado, guardar solo el comentario conserva los puntos");
  await page.evaluate(async (courseId) => {
    const { putJson } = await import("/api.js");
    const books = await (await fetch("/api/grades")).json();
    const item = books.find((b) => b.course.id === courseId).categories.flatMap((c) => c.items).find((i) => i.practice_id);
    await putJson(`/api/grades/components/${item.id}`, { name: item.name, max_points: item.max_points, weight_points: item.weight_points, practice_id: null, expected_scores: 1 });
  }, COURSE);
  await openReview();
  assert(!(await page.locator('.review-form input[name="score"]').count()), "desvinculado no debía haber campo de puntos");
  await page.fill('.review-form textarea[name="teacher_comment"]', "Bien");
  const [saved] = await Promise.all([
    page.waitForResponse((r) => r.url().endsWith(`/api/submissions/${created.id}/review`)),
    page.click('.review-form button:has-text("Guardar correccion")'),
  ]);
  assert(saved.ok() && (await saved.json()).score === 9, "los puntos guardados debían conservarse");

  step("docente: sin ítem vinculado, «Quitar puntos» borra los puntos guardados");
  await page.waitForSelector('.review-form:has-text("Puntos guardados: 9")');
  await page.fill('.review-form textarea[name="teacher_comment"]', "Borrador sin guardar");
  const [clearedReview] = await Promise.all([
    page.waitForResponse((r) => r.url().endsWith(`/api/submissions/${created.id}/review`)),
    page.click('.review-form button:has-text("Quitar puntos")'),
  ]);
  const clearedBody = await clearedReview.json();
  assert(clearedReview.ok() && clearedBody.score === null, "los puntos debían quitarse");
  assert(clearedBody.teacher_comment === "Bien", `no debía guardar el comentario sin guardar: ${clearedBody.teacher_comment}`);
  await page.waitForFunction(() => !document.querySelector(".review-form")?.textContent.includes("Puntos guardados"));
  assert(
    (await page.locator('.review-form textarea[name="teacher_comment"]').inputValue()) === "Bien",
    "tras «Quitar puntos» el formulario debía mostrar lo guardado, no el borrador",
  );
});
